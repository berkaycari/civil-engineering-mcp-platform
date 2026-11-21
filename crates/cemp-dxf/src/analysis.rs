//! 2D Intersection, OSNAP Extraction (`#76`) and Spatial Topology QA (`#82`) on DXF documents.

use crate::cad_model::{
    convert_dxf_entity, convert_raw_hatch, expand_block_hierarchy_checked,
    extract_block_definitions, extract_layer_records, resolve_drawing_units,
    strip_mtext_formatting, DxfCadEntity, DxfCadEntityKind, DxfDimensionSubtype,
};
use crate::error::DxfError;
use crate::mutation::{list_dxf_viewports, DxfViewportRecord};
use crate::query::load_dxf_document;
use crate::raw_scan::DxfRawCodePair;
use crate::units::DxfDrawingUnits;
use cemp_geometry::topology2d::{
    audit_topology_2d, closest_point_on_curve_2d, compute_curve_intersections_2d,
    compute_section_properties_2d, curve_fence_intersections_2d, curve_in_polygon_2d,
    curve_in_window_2d, extract_osnap_points_2d, measure_angle_and_curvature_2d,
    measure_closed_area_and_perimeter_2d, measure_curve_metrics_2d, measure_distance_2d,
    measure_single_closed_loop_2d, point_in_polygon_2d, validate_boundaries_and_islands_2d,
    validate_simple_polygon_2d, Curve2d, CurveSegmentMetric2d, ExtendMode, IntersectionKind2d,
    LoopAreaBreakdown2d, OsnapKind, Pt2, SectionProperties2d, TopologyAuditEntity,
    TopologyCollisionFinding, TopologyDuplicateFinding, TopologyNearGapFinding,
    TopologyOvershootFinding, Vertex2d,
};
use cemp_units::{
    EngineeringTable, EngineeringUnit, QuantityValue, TableCell, TableCellValue, TableColumn,
    TableDataType, TableDefinition, TableRow,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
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
        DxfCadEntityKind::Polyline {
            vertices,
            is_closed,
            is_3d,
            ..
        } if !*is_3d => Some(Curve2d::LwPolyline {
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

/// 2D axis-aligned bounding box in canonical SI meters (`#05`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DxfBbox2 {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl DxfBbox2 {
    fn from_bounds_iter<'a>(iter: impl Iterator<Item = &'a DxfBbox2>) -> Option<Self> {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut any = false;
        for b in iter {
            any = true;
            min_x = min_x.min(b.min_x);
            min_y = min_y.min(b.min_y);
            max_x = max_x.max(b.max_x);
            max_y = max_y.max(b.max_y);
        }
        any.then_some(Self {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    }

    fn center(&self) -> [f64; 2] {
        [
            0.5 * (self.min_x + self.max_x),
            0.5 * (self.min_y + self.max_y),
        ]
    }
}

/// Statistical outlier record detected during extents analysis (`#05`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfOutlierEntityRecord {
    pub handle: String,
    pub entity_type: String,
    pub layer: String,
    pub distance_from_core: f64,
    pub bbox: DxfBbox2,
}

/// Extents, configured limits, per-layer bounding boxes, and IQR outliers (`#05`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfExtentsAndOutliersReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub evaluated_entities: usize,
    pub total_extents: Option<DxfBbox2>,
    pub core_cluster_extents: Option<DxfBbox2>,
    pub configured_limits: DxfBbox2,
    pub extmin: [f64; 2],
    pub extmax: [f64; 2],
    pub limmin: [f64; 2],
    pub limmax: [f64; 2],
    pub width: f64,
    pub height: f64,
    pub center: [f64; 2],
    pub outlier_entities: Vec<DxfOutlierEntityRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_layer_extents: Option<BTreeMap<String, DxfBbox2>>,
}

/// Extracted ModelSpace block instance with merged ATTDEF defaults (`#44`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfExtractedBlockInstance {
    pub handle: String,
    pub block_name: String,
    pub layer: String,
    pub space: String,
    pub insertion_point: [f64; 3],
    pub scale: [f64; 3],
    pub rotation_deg: f64,
    pub attributes: BTreeMap<String, String>,
}

/// Aggregated BOM group row (`#44`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfBomGroupRow {
    pub block_name: String,
    pub group_attributes: BTreeMap<String, String>,
    pub count: usize,
    pub sample_handles: Vec<String>,
}

/// Block attribute extraction & BOM schedule report with validated `EngineeringTable` (`#44`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfBlockAttributeBomReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub total_instances: usize,
    pub instances: Vec<DxfExtractedBlockInstance>,
    pub aggregated_bom_rows: Vec<DxfBomGroupRow>,
    pub engineering_table: EngineeringTable,
}

/// Per-layer usage & purge-candidate audit record (`#12`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfLayerUsageRecord {
    pub name: String,
    pub modelspace_count: usize,
    pub paperspace_count: usize,
    pub block_def_count: usize,
    pub referencing_blocks: Vec<String>,
    pub is_purgeable: bool,
    pub is_locked: bool,
    pub is_frozen: bool,
    pub is_off: bool,
    pub is_plotted: bool,
}

/// Layer usage, purge candidate, DEFPOINTS violation, and layer `"0"` audit report (`#12`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfLayerUsageAuditReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub total_layers: usize,
    pub total_modelspace_entities: usize,
    pub empty_purgeable_layers: Vec<String>,
    pub empty_block_referenced_layers: BTreeMap<String, Vec<String>>,
    pub defpoints_violation_handles: Vec<String>,
    pub layer_zero_geometry_count: usize,
    pub is_clean: bool,
    pub layer_usage: Vec<DxfLayerUsageRecord>,
}

fn sorted_median(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut s = vals.to_vec();
    s.sort_by(f64::total_cmp);
    s[s.len() / 2]
}

/// Inspects drawing extents in SI meters, configured limits, per-layer extents, and IQR spatial outliers (`#05`).
pub fn inspect_dxf_extents_and_outliers(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    include_per_layer_extents: bool,
    outlier_iqr_multiplier: Option<f64>,
) -> Result<DxfExtentsAndOutliersReport, DxfError> {
    let k = outlier_iqr_multiplier.unwrap_or(3.0);
    if !k.is_finite() || k <= 0.0 {
        return Err(DxfError::MutationError(
            "outlier_iqr_multiplier must be finite and > 0".into(),
        ));
    }
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    struct EntBbox {
        handle: String,
        entity_type: String,
        layer: String,
        bbox: DxfBbox2,
        centroid: [f64; 2],
    }

    let mut records = Vec::new();
    for e in doc.drawing.entities() {
        let cad = convert_dxf_entity(e, scale, &tol)?;
        let Some(ref handle) = cad.handle else {
            continue;
        };
        let Some(b) = cad.bbox else { continue };
        let bbox = DxfBbox2 {
            min_x: b.min.x.value(),
            min_y: b.min.y.value(),
            max_x: b.max.x.value(),
            max_y: b.max.y.value(),
        };
        let centroid = bbox.center();
        records.push(EntBbox {
            handle: handle.clone(),
            entity_type: cad.entity_type,
            layer: cad.layer,
            bbox,
            centroid,
        });
    }

    let total_extents = DxfBbox2::from_bounds_iter(records.iter().map(|r| &r.bbox));
    let mut outliers = Vec::new();
    let mut outlier_handles = BTreeSet::new();
    if records.len() >= 5 {
        let xs: Vec<f64> = records.iter().map(|r| r.centroid[0]).collect();
        let ys: Vec<f64> = records.iter().map(|r| r.centroid[1]).collect();
        let mx = sorted_median(&xs);
        let my = sorted_median(&ys);
        let mut dists: Vec<(usize, f64)> = records
            .iter()
            .enumerate()
            .map(|(i, r)| (i, (r.centroid[0] - mx).hypot(r.centroid[1] - my)))
            .collect();
        dists.sort_by(|a, b| a.1.total_cmp(&b.1));
        let q1 = dists[dists.len() / 4].1;
        let q3 = dists[(dists.len() * 3) / 4].1;
        let iqr = q3 - q1;
        if iqr > 1e-6 {
            let threshold = q3 + k * iqr;
            for (idx, d) in dists {
                if d > threshold {
                    let r = &records[idx];
                    outlier_handles.insert(r.handle.clone());
                    outliers.push(DxfOutlierEntityRecord {
                        handle: r.handle.clone(),
                        entity_type: r.entity_type.clone(),
                        layer: r.layer.clone(),
                        distance_from_core: d,
                        bbox: r.bbox,
                    });
                }
            }
        }
    }

    let core_cluster_extents = DxfBbox2::from_bounds_iter(
        records
            .iter()
            .filter(|r| !outlier_handles.contains(&r.handle))
            .map(|r| &r.bbox),
    )
    .or(total_extents);

    let per_layer_extents = if include_per_layer_extents {
        let mut by_layer: BTreeMap<String, Vec<DxfBbox2>> = BTreeMap::new();
        for r in &records {
            by_layer.entry(r.layer.clone()).or_default().push(r.bbox);
        }
        Some(
            by_layer
                .into_iter()
                .filter_map(|(k, v)| DxfBbox2::from_bounds_iter(v.iter()).map(|b| (k, b)))
                .collect(),
        )
    } else {
        None
    };

    let limmin = [
        doc.drawing.header.minimum_drawing_limits.x * scale,
        doc.drawing.header.minimum_drawing_limits.y * scale,
    ];
    let limmax = [
        doc.drawing.header.maximum_drawing_limits.x * scale,
        doc.drawing.header.maximum_drawing_limits.y * scale,
    ];
    let configured_limits = DxfBbox2 {
        min_x: limmin[0],
        min_y: limmin[1],
        max_x: limmax[0],
        max_y: limmax[1],
    };
    let (extmin, extmax, width, height, center) = match total_extents {
        Some(b) => (
            [b.min_x, b.min_y],
            [b.max_x, b.max_y],
            b.max_x - b.min_x,
            b.max_y - b.min_y,
            b.center(),
        ),
        None => ([0.0, 0.0], [0.0, 0.0], 0.0, 0.0, [0.0, 0.0]),
    };

    Ok(DxfExtentsAndOutliersReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        evaluated_entities: records.len(),
        total_extents,
        core_cluster_extents,
        configured_limits,
        extmin,
        extmax,
        limmin,
        limmax,
        width,
        height,
        center,
        outlier_entities: outliers,
        per_layer_extents,
    })
}

/// Builds a validated `cemp_units::EngineeringTable` from grouped BOM rows (`#44`).
pub fn build_bom_engineering_table(
    doc_label: &str,
    group_tags: &[String],
    rows: &[DxfBomGroupRow],
) -> Result<EngineeringTable, DxfError> {
    let mut columns = vec![TableColumn {
        id: "block_name".to_string(),
        name: "Block Name".to_string(),
        data_type: TableDataType::Text,
        required: true,
    }];
    let mut seen_ids: BTreeSet<String> = ["block_name", "count", "sample_handles"]
        .into_iter()
        .map(str::to_string)
        .collect();
    for tag in group_tags {
        let base_id = format!("attr_{}", tag.trim().to_ascii_lowercase());
        if base_id.len() <= 5 || !seen_ids.insert(base_id.clone()) {
            continue;
        }
        columns.push(TableColumn {
            id: base_id,
            name: tag.clone(),
            data_type: TableDataType::Optional,
            required: false,
        });
    }
    columns.push(TableColumn {
        id: "count".to_string(),
        name: "Quantity".to_string(),
        data_type: TableDataType::Integer,
        required: true,
    });
    columns.push(TableColumn {
        id: "sample_handles".to_string(),
        name: "Sample Handles".to_string(),
        data_type: TableDataType::Text,
        required: false,
    });

    let mut table = EngineeringTable::new(TableDefinition {
        id: format!(
            "cad_bom_{}",
            doc_label.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        ),
        name: "CAD Block Attribute BOM".to_string(),
        worksheet: "CAD_BOM".to_string(),
        columns,
        provenance: None,
    });

    for (idx, row) in rows.iter().enumerate() {
        let mut cells = vec![TableCell {
            value: TableCellValue::Text(row.block_name.clone()),
            source: None,
        }];
        for col in &table.definition.columns[1..table.definition.columns.len() - 2] {
            let val = row
                .group_attributes
                .iter()
                .find(|(k, _)| format!("attr_{}", k.trim().to_ascii_lowercase()) == col.id)
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            cells.push(TableCell {
                value: if val.is_empty() {
                    TableCellValue::Empty
                } else {
                    TableCellValue::Text(val)
                },
                source: None,
            });
        }
        cells.push(TableCell {
            value: TableCellValue::Integer(row.count as i64),
            source: None,
        });
        cells.push(TableCell {
            value: TableCellValue::Text(row.sample_handles.join(", ")),
            source: None,
        });
        table.add_row(TableRow {
            id: format!("bom_row_{}", idx + 1),
            cells,
        });
    }

    let diags = table.validate();
    if let Some(first) = diags.first() {
        return Err(DxfError::MutationError(format!(
            "generated BOM EngineeringTable failed validation: {}",
            first.message
        )));
    }
    Ok(table)
}

/// Extracts ModelSpace block instances + merged ATTDEF defaults and aggregates grouped BOM rows (`#44`).
pub fn extract_dxf_block_attributes_bom(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    block_names: &[String],
    layer_filter: &[String],
    include_nested_blocks: bool,
    group_by_attribute_tags: &[String],
) -> Result<DxfBlockAttributeBomReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();
    let block_defs = extract_block_definitions(
        &doc.drawing,
        &doc.raw_scan,
        scale,
        &tol,
        include_nested_blocks,
    )?;
    let def_map: BTreeMap<String, _> = block_defs
        .iter()
        .map(|b| (b.name.to_ascii_uppercase(), b))
        .collect();

    let b_filter: BTreeSet<String> = block_names.iter().map(|s| s.to_ascii_uppercase()).collect();
    let l_filter: BTreeSet<String> = layer_filter
        .iter()
        .map(|s| s.to_ascii_uppercase())
        .collect();

    let mut instances = Vec::new();
    fn push_matching_insert(
        cad: &DxfCadEntity,
        def_map: &BTreeMap<String, &crate::cad_model::DxfBlockDefinition>,
        b_filter: &BTreeSet<String>,
        l_filter: &BTreeSet<String>,
        include_nested: bool,
        depth: usize,
        out: &mut Vec<DxfExtractedBlockInstance>,
    ) {
        if depth > 32 {
            return;
        }
        if let DxfCadEntityKind::Insert {
            block_name,
            insertion_point,
            scale: ins_scale,
            rotation_deg,
            attributes,
            ..
        } = &cad.kind
        {
            let b_upper = block_name.to_ascii_uppercase();
            let l_upper = cad.layer.to_ascii_uppercase();
            let match_block = b_filter.is_empty() || b_filter.contains(&b_upper);
            let match_layer = l_filter.is_empty() || l_filter.contains(&l_upper);
            if match_block && match_layer {
                let mut merged = BTreeMap::new();
                if let Some(def) = def_map.get(&b_upper) {
                    for ad in &def.attribute_definitions {
                        merged.insert(ad.tag.clone(), ad.default_value.clone());
                    }
                }
                for att in attributes {
                    merged.insert(att.tag.clone(), att.value.clone());
                }
                out.push(DxfExtractedBlockInstance {
                    handle: cad.handle.clone().unwrap_or_default(),
                    block_name: block_name.clone(),
                    layer: cad.layer.clone(),
                    space: "Model".to_string(),
                    insertion_point: [
                        insertion_point.x.value(),
                        insertion_point.y.value(),
                        insertion_point.z.value(),
                    ],
                    scale: *ins_scale,
                    rotation_deg: *rotation_deg,
                    attributes: merged,
                });
            }
            if include_nested {
                if let Some(def) = def_map.get(&b_upper) {
                    for child in &def.entities {
                        push_matching_insert(
                            child,
                            def_map,
                            b_filter,
                            l_filter,
                            true,
                            depth + 1,
                            out,
                        );
                    }
                }
            }
        }
    }

    for e in doc.drawing.entities() {
        let cad = convert_dxf_entity(e, scale, &tol)?;
        push_matching_insert(
            &cad,
            &def_map,
            &b_filter,
            &l_filter,
            include_nested_blocks,
            0,
            &mut instances,
        );
    }

    let mut groups: BTreeMap<String, DxfBomGroupRow> = BTreeMap::new();
    for inst in &instances {
        let mut group_attrs = BTreeMap::new();
        let mut key_parts = vec![inst.block_name.to_ascii_uppercase()];
        for tag in group_by_attribute_tags {
            let val = inst
                .attributes
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(tag))
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            key_parts.push(format!("{}={val}", tag.to_ascii_uppercase()));
            group_attrs.insert(tag.clone(), val);
        }
        let gk = key_parts.join("|");
        let row = groups.entry(gk).or_insert_with(|| DxfBomGroupRow {
            block_name: inst.block_name.clone(),
            group_attributes: group_attrs,
            count: 0,
            sample_handles: Vec::new(),
        });
        row.count += 1;
        if row.sample_handles.len() < 10 && !inst.handle.is_empty() {
            row.sample_handles.push(inst.handle.clone());
        }
    }
    let aggregated_bom_rows: Vec<DxfBomGroupRow> = groups.into_values().collect();
    let engineering_table = build_bom_engineering_table(
        &doc.fingerprint[..8.min(doc.fingerprint.len())],
        group_by_attribute_tags,
        &aggregated_bom_rows,
    )?;

    Ok(DxfBlockAttributeBomReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        total_instances: instances.len(),
        instances,
        aggregated_bom_rows,
        engineering_table,
    })
}

/// Audits per-layer ModelSpace/Block definition counts, empty purgeables, DEFPOINTS violations, and layer `"0"` usage (`#12`).
pub fn audit_dxf_layer_usage_and_orphans(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    include_empty_only: bool,
    limit: usize,
) -> Result<DxfLayerUsageAuditReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, _) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let records = extract_layer_records(&doc.drawing, &doc.raw_scan);
    let clayer = doc.drawing.header.current_layer.as_str();

    let mut map: BTreeMap<String, DxfLayerUsageRecord> = BTreeMap::new();
    let mut name_map: BTreeMap<String, String> = BTreeMap::new();
    for rec in records {
        let key = rec.name.to_ascii_uppercase();
        name_map.insert(key.clone(), rec.name.clone());
        map.insert(
            rec.name.clone(),
            DxfLayerUsageRecord {
                name: rec.name,
                modelspace_count: 0,
                paperspace_count: 0,
                block_def_count: 0,
                referencing_blocks: Vec::new(),
                is_purgeable: false,
                is_locked: rec.is_locked,
                is_frozen: rec.is_frozen,
                is_off: !rec.is_on,
                is_plotted: true,
            },
        );
    }

    let mut total_modelspace = 0usize;
    let mut defpoints_violation_handles = Vec::new();
    let mut layer_zero_geometry_count = 0usize;

    for e in doc.drawing.entities() {
        let l_key = e.common.layer.to_ascii_uppercase();
        if let Some(canon) = name_map.get(&l_key) {
            if let Some(r) = map.get_mut(canon) {
                r.modelspace_count += 1;
            }
        }
        total_modelspace += 1;
        let h_str = if e.common.handle.0 != 0 {
            format!("{:X}", e.common.handle.0)
        } else {
            String::new()
        };
        if l_key == "DEFPOINTS" {
            defpoints_violation_handles.push(h_str);
        } else if l_key == "0" && !matches!(e.specific, dxf::entities::EntityType::Insert(_)) {
            layer_zero_geometry_count += 1;
        }
    }
    for rh in &doc.raw_scan.model_hatches {
        if let Some(canon) = name_map.get(&rh.layer.to_ascii_uppercase()) {
            if let Some(r) = map.get_mut(canon) {
                r.modelspace_count += 1;
            }
        }
        total_modelspace += 1;
        if rh.layer.eq_ignore_ascii_case("DEFPOINTS") {
            defpoints_violation_handles.push(rh.handle.clone().unwrap_or_default());
        } else if rh.layer == "0" {
            layer_zero_geometry_count += 1;
        }
    }

    for b in doc.drawing.blocks() {
        if b.name.eq_ignore_ascii_case("*Model_Space")
            || b.name.eq_ignore_ascii_case("*Paper_Space")
        {
            continue;
        }
        for e in &b.entities {
            if let Some(canon) = name_map.get(&e.common.layer.to_ascii_uppercase()) {
                if let Some(r) = map.get_mut(canon) {
                    r.block_def_count += 1;
                    if !r.referencing_blocks.contains(&b.name) {
                        r.referencing_blocks.push(b.name.clone());
                    }
                }
            }
        }
    }
    for (bname, hatches) in &doc.raw_scan.block_hatches {
        for h in hatches {
            if let Some(canon) = name_map.get(&h.layer.to_ascii_uppercase()) {
                if let Some(r) = map.get_mut(canon) {
                    r.block_def_count += 1;
                    if !r.referencing_blocks.contains(bname) {
                        r.referencing_blocks.push(bname.clone());
                    }
                }
            }
        }
    }

    let mut empty_purgeable_layers = Vec::new();
    let mut empty_block_referenced_layers = BTreeMap::new();
    let mut rows = Vec::new();

    for rec in map.values_mut() {
        let protected = rec.name == "0"
            || rec.name.eq_ignore_ascii_case("DEFPOINTS")
            || rec.name.eq_ignore_ascii_case(clayer);
        let total = rec.modelspace_count + rec.paperspace_count + rec.block_def_count;
        if total == 0 && !protected {
            rec.is_purgeable = true;
            empty_purgeable_layers.push(rec.name.clone());
        } else if rec.modelspace_count == 0 && rec.paperspace_count == 0 && rec.block_def_count > 0
        {
            empty_block_referenced_layers.insert(rec.name.clone(), rec.referencing_blocks.clone());
        }
        if include_empty_only && total > 0 {
            continue;
        }
        if rows.len() < limit.max(1) {
            rows.push(rec.clone());
        }
    }

    let is_clean = empty_purgeable_layers.is_empty() && defpoints_violation_handles.is_empty();
    Ok(DxfLayerUsageAuditReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        total_layers: map.len(),
        total_modelspace_entities: total_modelspace,
        empty_purgeable_layers,
        empty_block_referenced_layers,
        defpoints_violation_handles,
        layer_zero_geometry_count,
        is_clean,
        layer_usage: rows,
    })
}

// ============================================================================
// CAD-X3: Advanced Selection (#16-#21, #48), Table Extract (#57), Boundary QA (#62)
// ============================================================================

/// Case-insensitive ASCII/Unicode wildcard glob matching supporting `*` and `?`.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let t: Vec<char> = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Clone, Debug)]
enum RegexAtom {
    AnyChar,
    Digit,
    Word,
    Space,
    Literal(char),
    Class {
        negated: bool,
        items: Vec<(char, char)>,
    },
    Group(Vec<Vec<RegexPiece>>),
}

#[derive(Clone, Debug)]
struct RegexPiece {
    atom: RegexAtom,
    min: usize,
    max: Option<usize>,
}

fn parse_regex_branch(
    chars: &[char],
    pos: &mut usize,
    stop_at_paren: bool,
) -> Result<Vec<Vec<RegexPiece>>, DxfError> {
    let mut alts = vec![Vec::new()];
    while *pos < chars.len() {
        let ch = chars[*pos];
        if ch == ')' && stop_at_paren {
            *pos += 1;
            return Ok(alts);
        }
        if ch == '|' {
            *pos += 1;
            alts.push(Vec::new());
            continue;
        }
        let atom = match ch {
            '^' | '$' => {
                // Anchors handled at branch top-level wrapper; treat inner unexpected ^/$ cleanly
                return Err(DxfError::InvalidQuery(
                    "anchors ^ and $ are supported only at pattern start/end".into(),
                ));
            }
            '.' => {
                *pos += 1;
                RegexAtom::AnyChar
            }
            '(' => {
                *pos += 1;
                let sub = parse_regex_branch(chars, pos, true)?;
                RegexAtom::Group(sub)
            }
            '[' => {
                *pos += 1;
                let mut negated = false;
                if *pos < chars.len() && chars[*pos] == '^' {
                    negated = true;
                    *pos += 1;
                }
                let mut items = Vec::new();
                let mut closed = false;
                while *pos < chars.len() {
                    if chars[*pos] == ']' {
                        *pos += 1;
                        closed = true;
                        break;
                    }
                    let c1 = if chars[*pos] == '\\' && *pos + 1 < chars.len() {
                        *pos += 1;
                        let ec = chars[*pos];
                        *pos += 1;
                        ec
                    } else {
                        let c = chars[*pos];
                        *pos += 1;
                        c
                    };
                    if *pos + 1 < chars.len() && chars[*pos] == '-' && chars[*pos + 1] != ']' {
                        *pos += 1;
                        let c2 = chars[*pos];
                        *pos += 1;
                        items.push((c1.min(c2), c1.max(c2)));
                    } else {
                        items.push((c1, c1));
                    }
                }
                if !closed {
                    return Err(DxfError::InvalidQuery(
                        "unterminated character class [...] in regex".into(),
                    ));
                }
                RegexAtom::Class { negated, items }
            }
            '\\' => {
                *pos += 1;
                if *pos >= chars.len() {
                    return Err(DxfError::InvalidQuery("trailing backslash in regex".into()));
                }
                let esc = chars[*pos];
                *pos += 1;
                match esc {
                    'd' => RegexAtom::Digit,
                    'w' => RegexAtom::Word,
                    's' => RegexAtom::Space,
                    other => RegexAtom::Literal(other),
                }
            }
            ')' => {
                return Err(DxfError::InvalidQuery("unmatched ')' in regex".into()));
            }
            other => {
                *pos += 1;
                RegexAtom::Literal(other)
            }
        };

        let (min, max) = if *pos < chars.len() {
            match chars[*pos] {
                '*' => {
                    *pos += 1;
                    (0, None)
                }
                '+' => {
                    *pos += 1;
                    (1, None)
                }
                '?' => {
                    *pos += 1;
                    (0, Some(1))
                }
                '{' => {
                    let save = *pos;
                    *pos += 1;
                    let mut num1 = String::new();
                    while *pos < chars.len() && chars[*pos].is_ascii_digit() {
                        num1.push(chars[*pos]);
                        *pos += 1;
                    }
                    if let Ok(m) = num1.parse::<usize>() {
                        if *pos < chars.len() && chars[*pos] == '}' {
                            *pos += 1;
                            (m, Some(m))
                        } else if *pos < chars.len() && chars[*pos] == ',' {
                            *pos += 1;
                            let mut num2 = String::new();
                            while *pos < chars.len() && chars[*pos].is_ascii_digit() {
                                num2.push(chars[*pos]);
                                *pos += 1;
                            }
                            if *pos < chars.len() && chars[*pos] == '}' {
                                *pos += 1;
                                if num2.is_empty() {
                                    (m, None)
                                } else if let Ok(n) = num2.parse::<usize>() {
                                    (m, Some(n.max(m)))
                                } else {
                                    *pos = save;
                                    (1, Some(1))
                                }
                            } else {
                                *pos = save;
                                (1, Some(1))
                            }
                        } else {
                            *pos = save;
                            (1, Some(1))
                        }
                    } else {
                        *pos = save;
                        (1, Some(1))
                    }
                }
                _ => (1, Some(1)),
            }
        } else {
            (1, Some(1))
        };
        alts.last_mut().unwrap().push(RegexPiece { atom, min, max });
    }
    if stop_at_paren {
        return Err(DxfError::InvalidQuery("unclosed '(' in regex".into()));
    }
    Ok(alts)
}

fn match_char_atom(atom: &RegexAtom, ch: char, case_sensitive: bool) -> bool {
    let fold = |c: char| {
        if case_sensitive {
            c
        } else {
            c.to_ascii_lowercase()
        }
    };
    match atom {
        RegexAtom::AnyChar => ch != '\n',
        RegexAtom::Digit => ch.is_ascii_digit(),
        RegexAtom::Word => ch.is_ascii_alphanumeric() || ch == '_',
        RegexAtom::Space => ch.is_whitespace(),
        RegexAtom::Literal(lit) => fold(ch) == fold(*lit),
        RegexAtom::Class { negated, items } => {
            let fc = fold(ch);
            let hit = items
                .iter()
                .any(|(lo, hi)| fc >= fold(*lo) && fc <= fold(*hi));
            if *negated {
                !hit
            } else {
                hit
            }
        }
        RegexAtom::Group(_) => false,
    }
}

fn eval_regex_seq(
    seq: &[RegexPiece],
    pi: usize,
    text: &[char],
    ti: usize,
    case_sensitive: bool,
    budget: &mut usize,
) -> Result<Vec<usize>, DxfError> {
    if *budget == 0 {
        return Err(DxfError::InvalidQuery(
            "regex evaluation step budget exceeded (ReDoS protection)".into(),
        ));
    }
    *budget -= 1;
    if pi == seq.len() {
        return Ok(vec![ti]);
    }
    let piece = &seq[pi];
    let max_rep = piece.max.unwrap_or(text.len().saturating_sub(ti));
    let mut stages = vec![vec![ti]];
    for _ in 0..max_rep {
        let mut next_stage = Vec::new();
        for &cur_ti in stages.last().unwrap() {
            match &piece.atom {
                RegexAtom::Group(alts) => {
                    for alt in alts {
                        for e in eval_regex_seq(alt, 0, text, cur_ti, case_sensitive, budget)? {
                            if (e > cur_ti || (e == cur_ti && piece.min == 0))
                                && !next_stage.contains(&e)
                            {
                                next_stage.push(e);
                            }
                        }
                    }
                }
                _ => {
                    if cur_ti < text.len()
                        && match_char_atom(&piece.atom, text[cur_ti], case_sensitive)
                        && !next_stage.contains(&(cur_ti + 1))
                    {
                        next_stage.push(cur_ti + 1);
                    }
                }
            }
        }
        if next_stage.is_empty() {
            break;
        }
        stages.push(next_stage);
    }

    let mut out = Vec::new();
    for cnt in (piece.min..stages.len()).rev() {
        for &mid_ti in &stages[cnt] {
            for end_ti in eval_regex_seq(seq, pi + 1, text, mid_ti, case_sensitive, budget)? {
                if !out.contains(&end_ti) {
                    out.push(end_ti);
                }
            }
        }
    }
    Ok(out)
}

fn is_word_boundary_at(text: &[char], idx: usize) -> bool {
    let prev_word = idx > 0 && (text[idx - 1].is_ascii_alphanumeric() || text[idx - 1] == '_');
    let next_word = idx < text.len() && (text[idx].is_ascii_alphanumeric() || text[idx] == '_');
    prev_word ^ next_word
}

/// Finds non-overlapping `[start_char_idx, end_char_idx)` spans matching `pattern` in `text`.
pub fn find_text_pattern_spans(
    text: &str,
    pattern: &str,
    is_regex: bool,
    case_sensitive: bool,
    whole_word: bool,
) -> Result<Vec<(usize, usize)>, DxfError> {
    if pattern.is_empty() || pattern.len() > 512 {
        return Err(DxfError::InvalidQuery(
            "text pattern must be 1..=512 characters".into(),
        ));
    }
    let text_chars: Vec<char> = text.chars().collect();
    if !is_regex {
        let pat_chars: Vec<char> = pattern.chars().collect();
        let mut spans = Vec::new();
        let mut i = 0usize;
        while i + pat_chars.len() <= text_chars.len() {
            let matched = text_chars[i..i + pat_chars.len()]
                .iter()
                .zip(pat_chars.iter())
                .all(|(&a, &b)| {
                    if case_sensitive {
                        a == b
                    } else {
                        a.eq_ignore_ascii_case(&b)
                    }
                });
            if matched
                && (!whole_word
                    || (is_word_boundary_at(&text_chars, i)
                        && is_word_boundary_at(&text_chars, i + pat_chars.len())))
            {
                spans.push((i, i + pat_chars.len()));
                i += pat_chars.len().max(1);
            } else {
                i += 1;
            }
        }
        return Ok(spans);
    }

    let mut pat_str = pattern.trim();
    let anchor_start = if let Some(rest) = pat_str.strip_prefix('^') {
        pat_str = rest;
        true
    } else {
        false
    };
    let anchor_end = if let Some(rest) = pat_str.strip_suffix('$') {
        pat_str = rest;
        true
    } else {
        false
    };
    let pat_chars: Vec<char> = pat_str.chars().collect();
    let mut pos = 0usize;
    let alts = parse_regex_branch(&pat_chars, &mut pos, false)?;

    let mut spans = Vec::new();
    let mut i = 0usize;
    while i <= text_chars.len() {
        if anchor_start && i != 0 {
            break;
        }
        let mut best_end: Option<usize> = None;
        for alt in &alts {
            let mut budget = 4096usize;
            for end in eval_regex_seq(alt, 0, &text_chars, i, case_sensitive, &mut budget)? {
                if anchor_end && end != text_chars.len() {
                    continue;
                }
                if whole_word
                    && (!is_word_boundary_at(&text_chars, i)
                        || !is_word_boundary_at(&text_chars, end))
                {
                    continue;
                }
                if best_end.is_none_or(|b| end > b) {
                    best_end = Some(end);
                }
            }
        }
        if let Some(end) = best_end {
            spans.push((i, end));
            i = if end > i { end } else { i + 1 };
        } else {
            i += 1;
        }
    }
    Ok(spans)
}

/// Replaces all non-overlapping matches of `pattern` in `text`, returning `(new_text, replacement_count)`.
pub fn replace_text_pattern(
    text: &str,
    pattern: &str,
    replace_with: &str,
    is_regex: bool,
    case_sensitive: bool,
    whole_word: bool,
) -> Result<(String, usize), DxfError> {
    let spans = find_text_pattern_spans(text, pattern, is_regex, case_sensitive, whole_word)?;
    if spans.is_empty() {
        return Ok((text.to_string(), 0));
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for (s, e) in &spans {
        for &c in &chars[cursor..*s] {
            out.push(c);
        }
        out.push_str(replace_with);
        cursor = *e;
    }
    for &c in &chars[cursor..] {
        out.push(c);
    }
    Ok((out, spans.len()))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfSelectionFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_pt: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pt: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polygon_vertices: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_fence: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_glob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_filter: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_locked_layers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_index: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_color_bylayer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_linetype_bylayer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_lineweight_bylayer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_any_bylayer_override: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_closed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_regex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension_subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_dimension_measurement: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_dimension_measurement: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_dimension_overridden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_name_glob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute_predicates: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DxfSelectAndFilterRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<DxfDrawingUnits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_fingerprint: Option<String>,
    pub mode: String,
    #[serde(flatten)]
    pub filter: DxfSelectionFilter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_regex: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole_word: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spaces: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfFenceHit {
    pub handle: String,
    pub distance_along_fence_m: f64,
    pub intersection_point: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfTextMatchRecord {
    pub handle: String,
    pub entity_type: String,
    pub space: String,
    pub layer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute_tag_or_cell: Option<String>,
    pub matched_text: String,
    pub full_text: String,
    pub location: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfSelectAndFilterReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub mode: String,
    pub matched_count: usize,
    pub matched_handles: Vec<String>,
    pub selection_digest: String,
    pub counts_by_type: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enclosed_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crossing_boundary_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polygon_area_m2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence_intersections: Option<Vec<DxfFenceHit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_summary_by_layer: Option<BTreeMap<String, usize>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_matches: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matches: Option<Vec<DxfTextMatchRecord>>,
    pub entities: Vec<DxfCadEntity>,
}

fn canonical_curve_or_bbox(cad: &DxfCadEntity) -> Option<Curve2d> {
    if let Some(c) = cad_entity_to_curve2d(cad) {
        return Some(c);
    }
    let b = cad.bbox?;
    let x0 = b.min.x.value();
    let y0 = b.min.y.value();
    let x1 = b.max.x.value();
    let y1 = b.max.y.value();
    if (x1 - x0).abs() <= 1e-9 && (y1 - y0).abs() <= 1e-9 {
        // Point-like TEXT/INSERT/POINT represented cleanly as tiny closed square or point segment
        Some(Curve2d::Line {
            start: Pt2 { x: x0, y: y0 },
            end: Pt2 { x: x0, y: y0 },
        })
    } else {
        Some(Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: x0,
                    y: y0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: x1,
                    y: y0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: x1,
                    y: y1,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: x0,
                    y: y1,
                    bulge: 0.0,
                },
            ],
            closed: true,
        })
    }
}

pub(crate) fn selection_handles_sha256(handles: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let mut sorted = handles.to_vec();
    sorted.sort();
    sorted.dedup();
    let mut hasher = Sha256::new();
    for h in &sorted {
        hasher.update(h.as_bytes());
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

pub(crate) type SelectionEvalOutput = (
    Vec<(String, DxfCadEntity, bool, bool)>,
    Option<f64>,
    Vec<DxfFenceHit>,
    BTreeMap<String, usize>,
);

pub(crate) fn evaluate_selection_filter_on_drawing(
    drawing: &dxf::Drawing,
    layer_flags: &BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    scale: f64,
    mode: &str,
    filter: &DxfSelectionFilter,
) -> Result<SelectionEvalOutput, DxfError> {
    let tol = cemp_geometry::GeometricTolerance::default();
    let locked_layers: BTreeSet<String> = layer_flags
        .iter()
        .filter(|(_, m)| m.is_locked)
        .map(|(k, _)| k.to_ascii_uppercase())
        .collect();

    let space_filter = filter.space.as_deref();
    let type_set: Option<BTreeSet<String>> = filter.entity_types.as_ref().map(|ts| {
        ts.iter()
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect()
    });
    let layer_list_set: Option<BTreeSet<String>> = filter.layer_filter.as_ref().map(|ls| {
        ls.iter()
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect()
    });

    let mut window_bounds: Option<(Pt2, Pt2)> = None;
    let mut polygon_pts: Option<Vec<Pt2>> = None;
    let mut poly_area: Option<f64> = None;

    match mode {
        "window" | "crossing_window" => {
            let (Some(min_a), Some(max_a)) = (filter.min_pt, filter.max_pt) else {
                return Err(DxfError::InvalidQuery(format!(
                    "mode '{mode}' requires min_pt and max_pt"
                )));
            };
            if !min_a[0].is_finite()
                || !min_a[1].is_finite()
                || !max_a[0].is_finite()
                || !max_a[1].is_finite()
                || min_a[0] >= max_a[0]
                || min_a[1] >= max_a[1]
            {
                return Err(DxfError::InvalidQuery(
                    "window requires min_pt < max_pt in both X and Y".into(),
                ));
            }
            window_bounds = Some((
                Pt2 {
                    x: min_a[0],
                    y: min_a[1],
                },
                Pt2 {
                    x: max_a[0],
                    y: max_a[1],
                },
            ));
        }
        "window_polygon" => {
            let raw = filter.polygon_vertices.as_ref().ok_or_else(|| {
                DxfError::InvalidQuery("window_polygon requires polygon_vertices".into())
            })?;
            let pts: Vec<Pt2> = raw
                .iter()
                .map(|p| Pt2::new(p[0], p[1]))
                .collect::<Result<_, _>>()?;
            poly_area = Some(validate_simple_polygon_2d(&pts, 1e-6)?);
            polygon_pts = Some(pts);
        }
        "crossing_polygon" => {
            let raw = filter.polygon_vertices.as_ref().ok_or_else(|| {
                DxfError::InvalidQuery("crossing_polygon requires polygon_vertices".into())
            })?;
            let pts: Vec<Pt2> = raw
                .iter()
                .map(|p| Pt2::new(p[0], p[1]))
                .collect::<Result<_, _>>()?;
            let is_fence = filter.is_fence.unwrap_or(false);
            if is_fence {
                if pts.len() < 2 {
                    return Err(DxfError::InvalidQuery(
                        "fence mode requires at least 2 polygon_vertices".into(),
                    ));
                }
            } else {
                poly_area = Some(validate_simple_polygon_2d(&pts, 1e-6)?);
            }
            polygon_pts = Some(pts);
        }
        "by_visual_properties" | "by_annotation_predicates" => {}
        other => {
            return Err(DxfError::InvalidQuery(format!(
                "unsupported selection filter mode '{other}'"
            )));
        }
    }

    if let Some(ref re) = filter.text_regex {
        let _ = find_text_pattern_spans("probe", re, true, true, false)?;
    }

    let mut matched_entities = Vec::new();
    let mut fence_hits = Vec::new();
    let mut override_summary_by_layer: BTreeMap<String, usize> = BTreeMap::new();

    for ent in drawing.entities() {
        let ent_space = if ent.common.is_in_paper_space {
            "PaperSpace"
        } else {
            "Model"
        };
        if let Some(sf) = space_filter {
            if !sf.eq_ignore_ascii_case("All")
                && !sf.eq_ignore_ascii_case("AllLayouts")
                && !sf.eq_ignore_ascii_case(ent_space)
            {
                continue;
            }
        }
        if filter.exclude_locked_layers.unwrap_or(false)
            && locked_layers.contains(&ent.common.layer.to_ascii_uppercase())
        {
            continue;
        }
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        let Some(ref handle) = cad.handle else {
            continue;
        };
        if let Some(ref lg) = filter.layer_glob {
            if !glob_match(lg, &cad.layer) {
                continue;
            }
        }
        if let Some(ref lset) = layer_list_set {
            if !lset.contains(&cad.layer.to_ascii_uppercase()) {
                continue;
            }
        }
        if let Some(ref tset) = type_set {
            if !tset.contains(&cad.entity_type.to_ascii_uppercase()) {
                continue;
            }
        }

        // Visual property checks (#20 or combined filter)
        let color_bylayer = ent.common.color.is_by_layer();
        let lt_name = if ent.common.line_type_name.trim().is_empty() {
            "BYLAYER"
        } else {
            ent.common.line_type_name.trim()
        };
        let lt_bylayer = lt_name.eq_ignore_ascii_case("BYLAYER");
        let lw_val = ent.common.lineweight_enum_value;
        let lw_bylayer = lw_val == -1 || lw_val == 0;
        let has_override =
            !color_bylayer || !lt_bylayer || lw_val > 0 || lw_val == -2 || lw_val == -3;

        if let Some(c) = filter.color_index {
            if cad.color_index != Some(c) {
                continue;
            }
        }
        if let Some(req) = filter.is_color_bylayer {
            if color_bylayer != req {
                continue;
            }
        }
        if let Some(ref lt_req) = filter.linetype {
            if !glob_match(lt_req, lt_name) {
                continue;
            }
        }
        if let Some(req) = filter.is_linetype_bylayer {
            if lt_bylayer != req {
                continue;
            }
        }
        if let Some(lw_req) = filter.lineweight {
            if i32::from(lw_val) != lw_req {
                continue;
            }
        }
        if let Some(req) = filter.is_lineweight_bylayer {
            if lw_bylayer != req {
                continue;
            }
        }
        if let Some(req) = filter.has_any_bylayer_override {
            if has_override != req {
                continue;
            }
        }
        if let Some(req_closed) = filter.is_closed {
            let is_cl = match &cad.kind {
                DxfCadEntityKind::LwPolyline { is_closed, .. }
                | DxfCadEntityKind::Polyline { is_closed, .. }
                | DxfCadEntityKind::Spline { is_closed, .. } => *is_closed,
                DxfCadEntityKind::Circle { .. } => true,
                _ => false,
            };
            if is_cl != req_closed {
                continue;
            }
        }
        if let Some(vis) = filter.visible {
            if ent.common.is_visible != vis {
                continue;
            }
        }

        // Annotation predicate checks (#21 or combined filter)
        if filter.text_regex.is_some()
            || filter.text_style.is_some()
            || filter.min_text_height.is_some()
            || filter.max_text_height.is_some()
        {
            let (txt_opt, style_opt, h_opt) = match &cad.kind {
                DxfCadEntityKind::Text {
                    value,
                    style,
                    height_m,
                    ..
                } => (Some(value.as_str()), Some(style.as_str()), Some(*height_m)),
                DxfCadEntityKind::MText {
                    plain_text,
                    style,
                    height_m,
                    ..
                } => (
                    Some(plain_text.as_str()),
                    Some(style.as_str()),
                    Some(*height_m),
                ),
                DxfCadEntityKind::Attribute {
                    value, height_m, ..
                } => (Some(value.as_str()), None, Some(*height_m)),
                DxfCadEntityKind::Dimension { override_text, .. } => {
                    (Some(override_text.as_deref().unwrap_or("<>")), None, None)
                }
                _ => (None, None, None),
            };
            if let Some(ref re) = filter.text_regex {
                let Some(txt) = txt_opt else { continue };
                if find_text_pattern_spans(txt, re, true, true, false)?.is_empty() {
                    continue;
                }
            }
            if let Some(ref req_st) = filter.text_style {
                if style_opt.is_none_or(|s| !s.eq_ignore_ascii_case(req_st)) {
                    continue;
                }
            }
            if let Some(min_h) = filter.min_text_height {
                if h_opt.is_none_or(|h| h < min_h - 1e-9) {
                    continue;
                }
            }
            if let Some(max_h) = filter.max_text_height {
                if h_opt.is_none_or(|h| h > max_h + 1e-9) {
                    continue;
                }
            }
        }

        if filter.dimension_subtype.is_some()
            || filter.min_dimension_measurement.is_some()
            || filter.max_dimension_measurement.is_some()
            || filter.is_dimension_overridden.is_some()
        {
            let DxfCadEntityKind::Dimension {
                subtype,
                actual_measurement,
                is_text_overridden,
                ..
            } = &cad.kind
            else {
                continue;
            };
            if let Some(ref sub_req) = filter.dimension_subtype {
                let st_name = match subtype {
                    crate::cad_model::DxfDimensionSubtype::LinearOrAligned => "linear_or_aligned",
                    crate::cad_model::DxfDimensionSubtype::Radial => "radial",
                    crate::cad_model::DxfDimensionSubtype::Diameter => "diameter",
                    crate::cad_model::DxfDimensionSubtype::Angular3Point => "angular_3point",
                    crate::cad_model::DxfDimensionSubtype::Ordinate => "ordinate",
                };
                if !st_name.eq_ignore_ascii_case(sub_req) {
                    continue;
                }
            }
            if let Some(min_m) = filter.min_dimension_measurement {
                if *actual_measurement < min_m - 1e-9 {
                    continue;
                }
            }
            if let Some(max_m) = filter.max_dimension_measurement {
                if *actual_measurement > max_m + 1e-9 {
                    continue;
                }
            }
            if let Some(ovr) = filter.is_dimension_overridden {
                if *is_text_overridden != ovr {
                    continue;
                }
            }
        }

        if filter.block_name_glob.is_some() || filter.attribute_predicates.is_some() {
            let DxfCadEntityKind::Insert {
                block_name,
                attributes,
                ..
            } = &cad.kind
            else {
                continue;
            };
            if let Some(ref bg) = filter.block_name_glob {
                if !glob_match(bg, block_name) {
                    continue;
                }
            }
            if let Some(ref apreds) = filter.attribute_predicates {
                let all_att_ok = apreds.iter().all(|(tag, pat)| {
                    attributes
                        .iter()
                        .find(|a| a.tag.eq_ignore_ascii_case(tag))
                        .is_some_and(|a| {
                            if let Some(regex_body) = pat.strip_prefix("=~") {
                                find_text_pattern_spans(&a.value, regex_body, true, true, false)
                                    .is_ok_and(|s| !s.is_empty())
                            } else {
                                a.value == *pat || glob_match(pat, &a.value)
                            }
                        })
                });
                if !all_att_ok {
                    continue;
                }
            }
        }

        // Spatial window / polygon / fence evaluation (#16-#19)
        let mut is_enclosed = false;
        let mut is_crossing_boundary = false;
        if let Some((wmin, wmax)) = window_bounds {
            let Some(curve) = canonical_curve_or_bbox(&cad) else {
                continue;
            };
            let inside_only = curve_in_window_2d(&curve, wmin, wmax, false, 1e-6);
            if mode == "window" {
                if !inside_only {
                    continue;
                }
                is_enclosed = true;
            } else {
                let crosses = curve_in_window_2d(&curve, wmin, wmax, true, 1e-6);
                if !crosses {
                    continue;
                }
                is_enclosed = inside_only;
                is_crossing_boundary = !inside_only;
            }
        } else if let Some(ref poly) = polygon_pts {
            let Some(curve) = canonical_curve_or_bbox(&cad) else {
                continue;
            };
            if mode == "crossing_polygon" && filter.is_fence.unwrap_or(false) {
                let hits = curve_fence_intersections_2d(&curve, poly, 1e-6);
                if hits.is_empty() {
                    continue;
                }
                for (dist, pt) in hits {
                    fence_hits.push(DxfFenceHit {
                        handle: handle.clone(),
                        distance_along_fence_m: dist,
                        intersection_point: [pt.x, pt.y, 0.0],
                    });
                }
                is_crossing_boundary = true;
            } else {
                let inside_only = curve_in_polygon_2d(&curve, poly, false, 1e-6);
                if mode == "window_polygon" {
                    if !inside_only {
                        continue;
                    }
                    is_enclosed = true;
                } else {
                    let crosses = curve_in_polygon_2d(&curve, poly, true, 1e-6);
                    if !crosses {
                        continue;
                    }
                    is_enclosed = inside_only;
                    is_crossing_boundary = !inside_only;
                }
            }
        }

        if has_override {
            *override_summary_by_layer
                .entry(cad.layer.clone())
                .or_insert(0) += 1;
        }
        matched_entities.push((handle.clone(), cad, is_enclosed, is_crossing_boundary));
    }

    fence_hits.sort_by(|a, b| {
        a.distance_along_fence_m
            .total_cmp(&b.distance_along_fence_m)
    });
    Ok((
        matched_entities,
        poly_area,
        fence_hits,
        override_summary_by_layer,
    ))
}

/// Advanced spatial, visual-property, annotation-predicate, and deep text selection on DXF (`#16`–`#21`, `#48`).
pub fn select_and_filter_dxf_entities(
    path: impl AsRef<Path>,
    request: &DxfSelectAndFilterRequest,
) -> Result<DxfSelectAndFilterReport, DxfError> {
    let doc = load_dxf_document(path)?;
    if let Some(ref exp) = request.expected_drawing_fingerprint {
        if !exp.eq_ignore_ascii_case(&doc.fingerprint) {
            return Err(DxfError::StaleDrawingRevision {
                expected: exp.clone(),
                actual: doc.fingerprint,
            });
        }
    }
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, request.unit_override)?;
    let offset = request.offset.unwrap_or(0);
    let limit = request.limit.unwrap_or(200).clamp(1, 2000);

    if request.mode == "text_find" {
        let pattern = request
            .pattern
            .as_deref()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| DxfError::InvalidQuery("text_find requires non-empty pattern".into()))?;
        let is_regex = request.is_regex.unwrap_or(false);
        let case_sensitive = request.case_sensitive.unwrap_or(false);
        let whole_word = request.whole_word.unwrap_or(false);
        let scopes: BTreeSet<String> = request
            .scopes
            .as_ref()
            .map(|s| s.iter().map(|v| v.to_ascii_lowercase()).collect())
            .unwrap_or_default();
        let want_scope = |name: &str| scopes.is_empty() || scopes.contains(name);
        let spaces_filter: BTreeSet<String> = request
            .spaces
            .as_ref()
            .map(|s| s.iter().map(|v| v.to_ascii_lowercase()).collect())
            .unwrap_or_default();
        let want_space =
            |sp: &str| spaces_filter.is_empty() || spaces_filter.contains(&sp.to_ascii_lowercase());
        let layer_set: BTreeSet<String> = request
            .filter
            .layer_filter
            .as_ref()
            .map(|ls| ls.iter().map(|l| l.to_ascii_uppercase()).collect())
            .unwrap_or_default();
        let tol = cemp_geometry::GeometricTolerance::default();

        let mut matches = Vec::new();
        let mut matched_handles_set = BTreeSet::new();
        let mut matched_entities = Vec::new();
        let mut counts_by_type: BTreeMap<String, usize> = BTreeMap::new();

        for ent in doc.drawing.entities() {
            let space = if ent.common.is_in_paper_space {
                "PaperSpace"
            } else {
                "Model"
            };
            if !want_space(space) {
                continue;
            }
            let cad = convert_dxf_entity(ent, scale, &tol)?;
            if !layer_set.is_empty() && !layer_set.contains(&cad.layer.to_ascii_uppercase()) {
                continue;
            }
            if let Some(ref lg) = request.filter.layer_glob {
                if !glob_match(lg, &cad.layer) {
                    continue;
                }
            }
            let Some(ref handle) = cad.handle else {
                continue;
            };
            let mut entity_hit = false;
            match &cad.kind {
                DxfCadEntityKind::Text {
                    value, location, ..
                } if want_scope("text") => {
                    let spans = find_text_pattern_spans(
                        value,
                        pattern,
                        is_regex,
                        case_sensitive,
                        whole_word,
                    )?;
                    if !spans.is_empty() {
                        let chars: Vec<char> = value.chars().collect();
                        let snippet: String = chars[spans[0].0..spans[0].1].iter().collect();
                        matches.push(DxfTextMatchRecord {
                            handle: handle.clone(),
                            entity_type: "TEXT".into(),
                            space: space.into(),
                            layer: cad.layer.clone(),
                            attribute_tag_or_cell: None,
                            matched_text: snippet,
                            full_text: value.clone(),
                            location: [location.x.value(), location.y.value(), location.z.value()],
                        });
                        entity_hit = true;
                    }
                }
                DxfCadEntityKind::MText {
                    plain_text,
                    insertion_point,
                    ..
                } if want_scope("mtext") => {
                    let spans = find_text_pattern_spans(
                        plain_text,
                        pattern,
                        is_regex,
                        case_sensitive,
                        whole_word,
                    )?;
                    if !spans.is_empty() {
                        let chars: Vec<char> = plain_text.chars().collect();
                        let snippet: String = chars[spans[0].0..spans[0].1].iter().collect();
                        matches.push(DxfTextMatchRecord {
                            handle: handle.clone(),
                            entity_type: "MTEXT".into(),
                            space: space.into(),
                            layer: cad.layer.clone(),
                            attribute_tag_or_cell: None,
                            matched_text: snippet,
                            full_text: plain_text.clone(),
                            location: [
                                insertion_point.x.value(),
                                insertion_point.y.value(),
                                insertion_point.z.value(),
                            ],
                        });
                        entity_hit = true;
                    }
                }
                DxfCadEntityKind::Insert { attributes, .. } if want_scope("attributes") => {
                    for att in attributes {
                        let spans = find_text_pattern_spans(
                            &att.value,
                            pattern,
                            is_regex,
                            case_sensitive,
                            whole_word,
                        )?;
                        if !spans.is_empty() {
                            let chars: Vec<char> = att.value.chars().collect();
                            let snippet: String = chars[spans[0].0..spans[0].1].iter().collect();
                            matches.push(DxfTextMatchRecord {
                                handle: handle.clone(),
                                entity_type: "ATTRIB".into(),
                                space: space.into(),
                                layer: cad.layer.clone(),
                                attribute_tag_or_cell: Some(att.tag.clone()),
                                matched_text: snippet,
                                full_text: att.value.clone(),
                                location: [
                                    att.location.x.value(),
                                    att.location.y.value(),
                                    att.location.z.value(),
                                ],
                            });
                            entity_hit = true;
                        }
                    }
                }
                DxfCadEntityKind::Dimension {
                    override_text: Some(ovr),
                    text_mid_point,
                    ..
                } if want_scope("dimensions") => {
                    let spans = find_text_pattern_spans(
                        ovr,
                        pattern,
                        is_regex,
                        case_sensitive,
                        whole_word,
                    )?;
                    if !spans.is_empty() {
                        let chars: Vec<char> = ovr.chars().collect();
                        let snippet: String = chars[spans[0].0..spans[0].1].iter().collect();
                        matches.push(DxfTextMatchRecord {
                            handle: handle.clone(),
                            entity_type: "DIMENSION".into(),
                            space: space.into(),
                            layer: cad.layer.clone(),
                            attribute_tag_or_cell: None,
                            matched_text: snippet,
                            full_text: ovr.clone(),
                            location: [
                                text_mid_point.x.value(),
                                text_mid_point.y.value(),
                                text_mid_point.z.value(),
                            ],
                        });
                        entity_hit = true;
                    }
                }
                _ => {}
            }
            if entity_hit && matched_handles_set.insert(handle.clone()) {
                *counts_by_type.entry(cad.entity_type.clone()).or_insert(0) += 1;
                matched_entities.push(cad);
            }
        }

        // Also scan raw MULTILEADER entities if present in headless DXF
        if want_scope("mleaders") && want_space("Model") {
            for u in &doc.raw_scan.model_unsupported {
                if !u.entity_type.eq_ignore_ascii_case("MULTILEADER") {
                    continue;
                }
                let Some(ref handle) = u.handle else {
                    continue;
                };
                if !layer_set.is_empty() && !layer_set.contains(&u.layer.to_ascii_uppercase()) {
                    continue;
                }
                for p in &u.raw_pairs {
                    if p.code == 304 && !p.value.is_empty() {
                        let spans = find_text_pattern_spans(
                            &p.value,
                            pattern,
                            is_regex,
                            case_sensitive,
                            whole_word,
                        )?;
                        if !spans.is_empty() {
                            let chars: Vec<char> = p.value.chars().collect();
                            let snippet: String = chars[spans[0].0..spans[0].1].iter().collect();
                            matches.push(DxfTextMatchRecord {
                                handle: handle.clone(),
                                entity_type: "MULTILEADER".into(),
                                space: "Model".into(),
                                layer: u.layer.clone(),
                                attribute_tag_or_cell: None,
                                matched_text: snippet,
                                full_text: p.value.clone(),
                                location: [0.0, 0.0, 0.0],
                            });
                            if matched_handles_set.insert(handle.clone()) {
                                *counts_by_type.entry("MULTILEADER".into()).or_insert(0) += 1;
                                matched_entities.push(crate::query::convert_raw_preserved(u));
                            }
                        }
                    }
                }
            }
        }

        let matched_handles: Vec<String> = matched_handles_set.into_iter().collect();
        let selection_digest = selection_handles_sha256(&matched_handles);
        let page: Vec<DxfCadEntity> = matched_entities
            .into_iter()
            .skip(offset)
            .take(limit)
            .collect();
        return Ok(DxfSelectAndFilterReport {
            drawing_fingerprint: doc.fingerprint,
            source_units,
            mode: "text_find".into(),
            matched_count: matched_handles.len(),
            matched_handles,
            selection_digest,
            counts_by_type,
            enclosed_handles: None,
            crossing_boundary_handles: None,
            polygon_area_m2: None,
            fence_intersections: None,
            override_summary_by_layer: None,
            total_matches: Some(matches.len()),
            matches: Some(matches),
            entities: page,
        });
    }

    let (items, poly_area, fence_hits, override_summary) = evaluate_selection_filter_on_drawing(
        &doc.drawing,
        &doc.raw_scan.layer_flags,
        scale,
        &request.mode,
        &request.filter,
    )?;

    let mut matched_handles = Vec::with_capacity(items.len());
    let mut enclosed_handles = Vec::new();
    let mut crossing_boundary_handles = Vec::new();
    let mut counts_by_type: BTreeMap<String, usize> = BTreeMap::new();
    let mut page_entities = Vec::new();

    for (idx, (h, cad, enc, cross)) in items.into_iter().enumerate() {
        matched_handles.push(h.clone());
        if enc {
            enclosed_handles.push(h.clone());
        }
        if cross {
            crossing_boundary_handles.push(h);
        }
        *counts_by_type.entry(cad.entity_type.clone()).or_insert(0) += 1;
        if idx >= offset && page_entities.len() < limit {
            page_entities.push(cad);
        }
    }

    let selection_digest = selection_handles_sha256(&matched_handles);
    Ok(DxfSelectAndFilterReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        mode: request.mode.clone(),
        matched_count: matched_handles.len(),
        matched_handles,
        selection_digest,
        counts_by_type,
        enclosed_handles: (request.mode == "crossing_window").then_some(enclosed_handles),
        crossing_boundary_handles: (request.mode == "crossing_window")
            .then_some(crossing_boundary_handles),
        polygon_area_m2: poly_area,
        fence_intersections: (!fence_hits.is_empty()
            || (request.mode == "crossing_polygon" && request.filter.is_fence.unwrap_or(false)))
        .then_some(fence_hits),
        override_summary_by_layer: (request.mode == "by_visual_properties")
            .then_some(override_summary),
        total_matches: None,
        matches: None,
        entities: page_entities,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfTableExtractReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub extraction_mode: String,
    pub num_rows: usize,
    pub num_columns: usize,
    pub raw_cells: Vec<Vec<String>>,
    pub engineering_table: EngineeringTable,
    pub unassigned_texts: Vec<String>,
}

fn infer_column_unit_and_type(
    header: &str,
    col_vals: &[&str],
    override_unit: Option<&str>,
) -> TableDataType {
    let hdr_low = header.to_ascii_lowercase();
    if let Some(u) = override_unit {
        return match u.to_ascii_lowercase().as_str() {
            "m" => TableDataType::Quantity(EngineeringUnit::M),
            "mm" => TableDataType::Quantity(EngineeringUnit::Mm),
            "cm" => TableDataType::Quantity(EngineeringUnit::Cm),
            "m2" | "m^2" => TableDataType::Quantity(EngineeringUnit::M2),
            "m3" | "m^3" => TableDataType::Quantity(EngineeringUnit::M3),
            "kg" => TableDataType::Quantity(EngineeringUnit::Kg),
            "kn" => TableDataType::Quantity(EngineeringUnit::KN),
            _ => TableDataType::Number,
        };
    }
    let all_int = !col_vals.is_empty() && col_vals.iter().all(|v| v.trim().parse::<i64>().is_ok());
    let all_float =
        !col_vals.is_empty() && col_vals.iter().all(|v| v.trim().parse::<f64>().is_ok());
    if all_float || all_int {
        if hdr_low.contains("(m2)") || hdr_low.contains("[m2]") {
            return TableDataType::Quantity(EngineeringUnit::M2);
        }
        if hdr_low.contains("(m3)") || hdr_low.contains("[m3]") {
            return TableDataType::Quantity(EngineeringUnit::M3);
        }
        if hdr_low.contains("(kg)") || hdr_low.contains("[kg]") {
            return TableDataType::Quantity(EngineeringUnit::Kg);
        }
        if hdr_low.contains("(kn)") || hdr_low.contains("[kn]") {
            return TableDataType::Quantity(EngineeringUnit::KN);
        }
        if hdr_low.contains("(m)") || hdr_low.contains("[m]") {
            return TableDataType::Quantity(EngineeringUnit::M);
        }
        if hdr_low.contains("(mm)") || hdr_low.contains("[mm]") {
            return TableDataType::Quantity(EngineeringUnit::Mm);
        }
        return if all_int {
            TableDataType::Integer
        } else {
            TableDataType::Number
        };
    }
    TableDataType::Text
}

/// Converts raw string table rows into a validated `cemp_units::EngineeringTable` (`#57`).
pub fn build_extracted_engineering_table(
    doc_label: &str,
    raw_cells: &[Vec<String>],
    header_row_index: usize,
    column_unit_overrides: &BTreeMap<String, String>,
) -> Result<EngineeringTable, DxfError> {
    if raw_cells.is_empty() || raw_cells[0].is_empty() {
        return Err(DxfError::MutationError(
            "cannot build EngineeringTable from empty extracted cells".into(),
        ));
    }
    let header_idx = header_row_index.min(raw_cells.len().saturating_sub(1));
    let num_cols = raw_cells.iter().map(Vec::len).max().unwrap_or(0);
    let headers: Vec<String> = (0..num_cols)
        .map(|c| {
            raw_cells[header_idx]
                .get(c)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("col_{}", c + 1))
        })
        .collect();
    let data_rows: Vec<&Vec<String>> = raw_cells.iter().skip(header_idx + 1).collect();

    let mut seen_ids = BTreeSet::new();
    let mut columns = Vec::with_capacity(num_cols);
    for (c, h_name) in headers.iter().enumerate() {
        let mut col_id: String = h_name
            .to_ascii_lowercase()
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect();
        col_id = col_id.trim_matches('_').to_string();
        if col_id.is_empty() {
            col_id = format!("col_{}", c + 1);
        }
        if !seen_ids.insert(col_id.clone()) {
            col_id = format!("{col_id}_{}", c + 1);
            seen_ids.insert(col_id.clone());
        }
        let col_vals: Vec<&str> = data_rows
            .iter()
            .filter_map(|r| r.get(c).map(String::as_str))
            .filter(|s| !s.trim().is_empty())
            .collect();
        let override_u = column_unit_overrides.get(h_name).map(String::as_str);
        let dtype = infer_column_unit_and_type(h_name, &col_vals, override_u);
        columns.push(TableColumn {
            id: col_id,
            name: h_name.clone(),
            data_type: dtype,
            required: false,
        });
    }

    let mut table = EngineeringTable::new(TableDefinition {
        id: format!(
            "cad_table_{}",
            doc_label.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        ),
        name: "Extracted CAD Schedule Table".to_string(),
        worksheet: "CAD_TABLE".to_string(),
        columns: columns.clone(),
        provenance: None,
    });

    for (r_idx, row) in data_rows.iter().enumerate() {
        let mut cells = Vec::with_capacity(num_cols);
        for (c, col) in columns.iter().enumerate() {
            let raw = row.get(c).map(|s| s.trim()).unwrap_or("");
            let val = if raw.is_empty() {
                TableCellValue::Empty
            } else {
                match col.data_type {
                    TableDataType::Integer => raw
                        .parse::<i64>()
                        .map(TableCellValue::Integer)
                        .unwrap_or_else(|_| TableCellValue::Text(raw.to_string())),
                    TableDataType::Number => raw
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .map(TableCellValue::Number)
                        .unwrap_or_else(|| TableCellValue::Text(raw.to_string())),
                    TableDataType::Quantity(unit) => raw
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .and_then(|v| QuantityValue::new(v, unit).ok())
                        .map(TableCellValue::Quantity)
                        .unwrap_or_else(|| TableCellValue::Text(raw.to_string())),
                    _ => TableCellValue::Text(raw.to_string()),
                }
            };
            cells.push(TableCell {
                value: val,
                source: None,
            });
        }
        table.add_row(TableRow {
            id: format!("row_{}", r_idx + 1),
            cells,
        });
    }

    let diags = table.validate();
    if let Some(first) = diags.first() {
        return Err(DxfError::MutationError(format!(
            "extracted CAD EngineeringTable failed validation: {}",
            first.message
        )));
    }
    Ok(table)
}

/// Extracts a spatially reconstructed DXF line+text table inside `grid_window_m` into a typed `EngineeringTable` (`#57`).
pub fn extract_dxf_table_to_engineering_table(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    table_handle: Option<&str>,
    grid_window_m: Option<DxfBbox2>,
    header_row_index: usize,
    column_unit_overrides: &BTreeMap<String, String>,
) -> Result<DxfTableExtractReport, DxfError> {
    if let Some(th) = table_handle {
        if grid_window_m.is_none() {
            return Err(DxfError::MutationError(format!(
                "Extracting native ACAD_TABLE by table_handle '{th}' requires LIVE_AUTOCAD_DOTNET or provide grid_window for spatial DXF grid reconstruction"
            )));
        }
    }
    let bbox = grid_window_m.ok_or_else(|| {
        DxfError::InvalidQuery(
            "table_extract_to_engineering_table requires grid_window or table_handle".into(),
        )
    })?;
    if !bbox.min_x.is_finite()
        || !bbox.min_y.is_finite()
        || !bbox.max_x.is_finite()
        || !bbox.max_y.is_finite()
        || bbox.min_x >= bbox.max_x
        || bbox.min_y >= bbox.max_y
    {
        return Err(DxfError::InvalidQuery(
            "grid_window must have finite min < max".into(),
        ));
    }

    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut xs_raw: Vec<f64> = Vec::new();
    let mut ys_raw: Vec<f64> = Vec::new();
    let mut texts: Vec<(f64, f64, String)> = Vec::new();

    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        let seg_box = |p0: (f64, f64), p1: (f64, f64), xs: &mut Vec<f64>, ys: &mut Vec<f64>| {
            let in_win = p0.0.max(p1.0) >= bbox.min_x - 1e-4
                && p0.0.min(p1.0) <= bbox.max_x + 1e-4
                && p0.1.max(p1.1) >= bbox.min_y - 1e-4
                && p0.1.min(p1.1) <= bbox.max_y + 1e-4;
            if !in_win {
                return;
            }
            if (p0.0 - p1.0).abs() <= 1e-4 && (p0.1 - p1.1).abs() > 1e-3 {
                xs.push(0.5 * (p0.0 + p1.0));
                ys.push(p0.1);
                ys.push(p1.1);
            } else if (p0.1 - p1.1).abs() <= 1e-4 && (p0.0 - p1.0).abs() > 1e-3 {
                ys.push(0.5 * (p0.1 + p1.1));
                xs.push(p0.0);
                xs.push(p1.0);
            }
        };

        match &cad.kind {
            DxfCadEntityKind::Line { start, end, .. } => {
                seg_box(
                    (start.x.value(), start.y.value()),
                    (end.x.value(), end.y.value()),
                    &mut xs_raw,
                    &mut ys_raw,
                );
            }
            DxfCadEntityKind::LwPolyline {
                vertices,
                is_closed,
                ..
            } if vertices.len() >= 2 => {
                let n = vertices.len();
                let sc = if *is_closed { n } else { n - 1 };
                for i in 0..sc {
                    let a = &vertices[i];
                    let b = &vertices[(i + 1) % n];
                    seg_box((a.x_m, a.y_m), (b.x_m, b.y_m), &mut xs_raw, &mut ys_raw);
                }
            }
            DxfCadEntityKind::Text {
                value, location, ..
            } => {
                let x = location.x.value();
                let y = location.y.value();
                if x >= bbox.min_x - 1e-4
                    && x <= bbox.max_x + 1e-4
                    && y >= bbox.min_y - 1e-4
                    && y <= bbox.max_y + 1e-4
                {
                    texts.push((x, y, value.clone()));
                }
            }
            DxfCadEntityKind::MText {
                plain_text,
                insertion_point,
                ..
            } => {
                let x = insertion_point.x.value();
                let y = insertion_point.y.value();
                if x >= bbox.min_x - 1e-4
                    && x <= bbox.max_x + 1e-4
                    && y >= bbox.min_y - 1e-4
                    && y <= bbox.max_y + 1e-4
                {
                    texts.push((x, y, plain_text.clone()));
                }
            }
            _ => {}
        }
    }

    let cluster_coords = |mut vals: Vec<f64>| -> Vec<f64> {
        vals.sort_by(|a, b| a.total_cmp(b));
        let mut out: Vec<f64> = Vec::new();
        for v in vals {
            if let Some(last) = out.last_mut() {
                if (v - *last).abs() <= 1e-3 {
                    *last = 0.5 * (*last + v);
                    continue;
                }
            }
            out.push(v);
        }
        out
    };

    let col_lines = cluster_coords(xs_raw);
    let mut row_lines = cluster_coords(ys_raw);
    // Top-to-bottom order in Y descending for table rows
    row_lines.sort_by(|a, b| b.total_cmp(a));

    if col_lines.len() < 2 || row_lines.len() < 2 {
        return Err(DxfError::MutationError(
            "spatial grid reconstruction requires at least 2 column lines and 2 row lines inside grid_window".into(),
        ));
    }

    let num_cols = col_lines.len() - 1;
    let num_rows = row_lines.len() - 1;
    let mut raw_cells = vec![vec![String::new(); num_cols]; num_rows];
    let mut unassigned_texts = Vec::new();

    for (tx, ty, txt) in texts {
        let col_idx =
            (0..num_cols).find(|&c| tx >= col_lines[c] - 1e-3 && tx <= col_lines[c + 1] + 1e-3);
        let row_idx =
            (0..num_rows).find(|&r| ty <= row_lines[r] + 1e-3 && ty >= row_lines[r + 1] - 1e-3);
        if let (Some(r), Some(c)) = (row_idx, col_idx) {
            if !raw_cells[r][c].is_empty() {
                raw_cells[r][c].push(' ');
            }
            raw_cells[r][c].push_str(txt.trim());
        } else {
            unassigned_texts.push(txt);
        }
    }

    let engineering_table = build_extracted_engineering_table(
        &doc.fingerprint[..8.min(doc.fingerprint.len())],
        &raw_cells,
        header_row_index,
        column_unit_overrides,
    )?;

    Ok(DxfTableExtractReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        extraction_mode: "spatial_grid_reconstruction".to_string(),
        num_rows,
        num_columns: num_cols,
        raw_cells,
        engineering_table,
        unassigned_texts,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfBoundaryGapDiagnostic {
    pub handle: String,
    pub gap_start_m: [f64; 3],
    pub gap_end_m: [f64; 3],
    pub gap_distance_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfSelfIntersectionDiagnostic {
    pub handle: String,
    pub point_m: [f64; 3],
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfBoundaryClosureReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub evaluated_entities: usize,
    pub all_boundaries_valid: bool,
    pub valid_closed_loops_count: usize,
    pub open_gap_diagnostics: Vec<DxfBoundaryGapDiagnostic>,
    pub self_intersections: Vec<DxfSelfIntersectionDiagnostic>,
    pub island_containment_errors: Vec<String>,
    pub net_valid_area_m2: f64,
    pub total_findings: usize,
    pub is_clean: bool,
}

/// Validates closed boundary watertightness, self-intersections, and island containment (`#62`).
pub fn validate_dxf_boundary_closure_and_islands(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    outer_handles: &[String],
    island_handles: &[String],
    layer_filter: &[String],
    max_gap_search_m: f64,
) -> Result<DxfBoundaryClosureReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let norm = |s: &str| {
        s.trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X")
            .to_ascii_uppercase()
    };
    let outer_set: BTreeSet<String> = outer_handles.iter().map(|s| norm(s)).collect();
    let island_set: BTreeSet<String> = island_handles.iter().map(|s| norm(s)).collect();
    let layer_set: BTreeSet<String> = layer_filter
        .iter()
        .map(|l| l.trim().to_ascii_uppercase())
        .filter(|l| !l.is_empty())
        .collect();

    let mut outer_curves = Vec::new();
    let mut island_curves = Vec::new();
    let mut evaluated = 0usize;

    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        let Some(ref handle) = cad.handle else {
            continue;
        };
        let hn = norm(handle);
        if !outer_set.is_empty() || !island_set.is_empty() {
            if outer_set.contains(&hn) {
                if let Some(c) = cad_entity_to_curve2d(&cad) {
                    outer_curves.push((handle.clone(), c));
                    evaluated += 1;
                }
            } else if island_set.contains(&hn) {
                if let Some(c) = cad_entity_to_curve2d(&cad) {
                    island_curves.push((handle.clone(), c));
                    evaluated += 1;
                }
            }
            continue;
        }
        if !layer_set.is_empty() && !layer_set.contains(&cad.layer.to_ascii_uppercase()) {
            continue;
        }
        if let Some(c) = cad_entity_to_curve2d(&cad) {
            outer_curves.push((handle.clone(), c));
            evaluated += 1;
        }
    }

    let rep = validate_boundaries_and_islands_2d(&outer_curves, &island_curves, max_gap_search_m);
    let open_gap_diagnostics: Vec<DxfBoundaryGapDiagnostic> = rep
        .open_gap_diagnostics
        .into_iter()
        .map(|g| DxfBoundaryGapDiagnostic {
            handle: g.handle,
            gap_start_m: [g.gap_start.x, g.gap_start.y, 0.0],
            gap_end_m: [g.gap_end.x, g.gap_end.y, 0.0],
            gap_distance_m: g.gap_distance_m,
        })
        .collect();
    let self_intersections: Vec<DxfSelfIntersectionDiagnostic> = rep
        .self_intersections
        .into_iter()
        .map(|s| DxfSelfIntersectionDiagnostic {
            handle: s.handle,
            point_m: [s.point.x, s.point.y, 0.0],
            detail: s.detail,
        })
        .collect();
    let total_findings =
        open_gap_diagnostics.len() + self_intersections.len() + rep.island_containment_errors.len();
    let is_clean = rep.all_boundaries_valid && total_findings == 0;

    Ok(DxfBoundaryClosureReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        evaluated_entities: evaluated,
        all_boundaries_valid: rep.all_boundaries_valid,
        valid_closed_loops_count: rep.valid_closed_loops_count,
        open_gap_diagnostics,
        self_intersections,
        island_containment_errors: rep.island_containment_errors,
        net_valid_area_m2: rep.net_valid_area_m2,
        total_findings,
        is_clean,
    })
}

// ---------------------------------------------------------------------------
// CAD-X5: Engineering Measurements, Quantity Takeoff & Geometry Cross-Checks
// ---------------------------------------------------------------------------

fn norm_handle_cadx5(s: &str) -> String {
    let trimmed = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    let no_zero = trimmed.trim_start_matches('0');
    if no_zero.is_empty() && !trimmed.is_empty() {
        "0".to_string()
    } else {
        no_zero.to_ascii_uppercase()
    }
}

fn layer_matches_filter_cadx5(layer: &str, filter: &[String]) -> bool {
    if filter.is_empty() {
        return true;
    }
    let layer_upper = layer.trim().to_ascii_uppercase();
    filter.iter().any(|f| {
        let pat = f.trim();
        if pat.is_empty() {
            return false;
        }
        glob_match(&pat.to_ascii_uppercase(), &layer_upper)
    })
}

/// Parses raw DXF `HATCH` boundary loops (`code 92..`) into `(is_external, Curve2d)` pairs.
fn extract_raw_hatch_boundary_loops(
    raw_pairs: &[DxfRawCodePair],
    scale: f64,
) -> Vec<(bool, Curve2d)> {
    let mut loops = Vec::new();
    let mut i = 0usize;
    while i < raw_pairs.len() {
        if raw_pairs[i].code == 92 {
            let path_flag = raw_pairs[i].value.trim().parse::<i32>().unwrap_or(0);
            let is_external = (path_flag & 1) != 0;
            let is_polyline = (path_flag & 2) != 0;
            i += 1;
            if is_polyline {
                let mut is_closed = true;
                let mut count: Option<usize> = None;
                let mut verts: Vec<Vertex2d> = Vec::new();
                while i < raw_pairs.len() {
                    let c = raw_pairs[i].code;
                    if c == 92 || c == 75 || c == 97 || c == 98 {
                        break;
                    }
                    let v = raw_pairs[i].value.trim();
                    match c {
                        73 => is_closed = v.parse::<i32>().unwrap_or(1) != 0,
                        93 => count = v.parse::<usize>().ok(),
                        10 => {
                            let x = v.parse::<f64>().unwrap_or(0.0) * scale;
                            verts.push(Vertex2d {
                                x,
                                y: 0.0,
                                bulge: 0.0,
                            });
                        }
                        20 => {
                            if let Some(last) = verts.last_mut() {
                                last.y = v.parse::<f64>().unwrap_or(0.0) * scale;
                            }
                        }
                        42 => {
                            if let Some(last) = verts.last_mut() {
                                last.bulge = v.parse::<f64>().unwrap_or(0.0);
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                    if let Some(n) = count {
                        if verts.len() >= n {
                            // peek if next isn't code 20 or 42 for last vertex
                            if i < raw_pairs.len() && !matches!(raw_pairs[i].code, 20 | 42) {
                                break;
                            }
                        }
                    }
                }
                if verts.len() >= 2 {
                    loops.push((
                        is_external,
                        Curve2d::LwPolyline {
                            vertices: verts,
                            closed: is_closed,
                        },
                    ));
                }
                continue;
            } else {
                // Non-polyline boundary edge loop
                let mut edge_pts: Vec<(Pt2, Pt2)> = Vec::new();
                let mut circle_or_arc: Option<Curve2d> = None;
                let mut cur_x1 = 0.0_f64;
                let mut cur_y1 = 0.0_f64;
                let mut cur_x2 = 0.0_f64;
                let mut cur_y2 = 0.0_f64;
                let mut edge_type: Option<i32> = None;
                let mut rad = 0.0_f64;
                let mut sa = 0.0_f64;
                let mut ea = 0.0_f64;
                let mut ccw = true;
                let mut expected_edges: usize = 0;

                let flush_edge = |etype: Option<i32>,
                                  x1: f64,
                                  y1: f64,
                                  x2: f64,
                                  y2: f64,
                                  r: f64,
                                  s: f64,
                                  e: f64,
                                  is_ccw: bool,
                                  segs: &mut Vec<(Pt2, Pt2)>,
                                  ca: &mut Option<Curve2d>| {
                    match etype {
                        Some(1) => segs.push((Pt2 { x: x1, y: y1 }, Pt2 { x: x2, y: y2 })),
                        Some(2) if r > 0.0 => {
                            let sweep = if is_ccw { e - s } else { s - e }.abs();
                            if sweep >= 359.9 {
                                *ca = Some(Curve2d::Circle {
                                    center: Pt2 { x: x1, y: y1 },
                                    radius: r,
                                });
                            } else {
                                segs.push((
                                    Pt2 {
                                        x: x1 + r * s.to_radians().cos(),
                                        y: y1 + r * s.to_radians().sin(),
                                    },
                                    Pt2 {
                                        x: x1 + r * e.to_radians().cos(),
                                        y: y1 + r * e.to_radians().sin(),
                                    },
                                ));
                            }
                        }
                        _ => {}
                    }
                };

                while i < raw_pairs.len() {
                    let c = raw_pairs[i].code;
                    if c == 92 || c == 75 || c == 97 || c == 98 {
                        break;
                    }
                    let v = raw_pairs[i].value.trim();
                    match c {
                        93 => expected_edges = v.parse::<usize>().unwrap_or(0),
                        72 => {
                            flush_edge(
                                edge_type,
                                cur_x1,
                                cur_y1,
                                cur_x2,
                                cur_y2,
                                rad,
                                sa,
                                ea,
                                ccw,
                                &mut edge_pts,
                                &mut circle_or_arc,
                            );
                            edge_type = v.parse::<i32>().ok();
                            ccw = true;
                        }
                        10 => cur_x1 = v.parse::<f64>().unwrap_or(0.0) * scale,
                        20 => cur_y1 = v.parse::<f64>().unwrap_or(0.0) * scale,
                        11 => cur_x2 = v.parse::<f64>().unwrap_or(0.0) * scale,
                        21 => cur_y2 = v.parse::<f64>().unwrap_or(0.0) * scale,
                        40 => rad = v.parse::<f64>().unwrap_or(0.0) * scale,
                        50 => sa = v.parse::<f64>().unwrap_or(0.0),
                        51 => ea = v.parse::<f64>().unwrap_or(0.0),
                        73 => ccw = v.parse::<i32>().unwrap_or(1) != 0,
                        _ => {}
                    }
                    i += 1;
                    if expected_edges > 0 && edge_pts.len() >= expected_edges {
                        break;
                    }
                }
                flush_edge(
                    edge_type,
                    cur_x1,
                    cur_y1,
                    cur_x2,
                    cur_y2,
                    rad,
                    sa,
                    ea,
                    ccw,
                    &mut edge_pts,
                    &mut circle_or_arc,
                );
                if let Some(c) = circle_or_arc {
                    loops.push((is_external, c));
                } else if edge_pts.len() >= 2 {
                    let verts = edge_pts
                        .iter()
                        .map(|(a, _)| Vertex2d {
                            x: a.x,
                            y: a.y,
                            bulge: 0.0,
                        })
                        .collect();
                    loops.push((
                        is_external,
                        Curve2d::LwPolyline {
                            vertices: verts,
                            closed: true,
                        },
                    ));
                }
                continue;
            }
        }
        i += 1;
    }
    loops
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfCurveMeasurementEntity {
    pub handle: String,
    pub entity_type: String,
    pub layer: String,
    pub length_m: f64,
    pub chord_length_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sagitta_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_angle_deg: Option<f64>,
    pub is_closed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<CurveSegmentMetric2d>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfCurveMeasurementsReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub entities: Vec<DxfCurveMeasurementEntity>,
    pub total_length_m: f64,
    pub display_unit_totals: BTreeMap<String, f64>,
}

/// Measures handle-addressed 2D curve lengths, chords, radii, sagittas, and segment breakdowns (`#71`).
pub fn measure_dxf_curves(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    handles: &[String],
    include_segment_breakdown: bool,
) -> Result<DxfCurveMeasurementsReport, DxfError> {
    if handles.is_empty() {
        return Err(DxfError::InvalidQuery(
            "measure_curves requires at least one non-empty handle".into(),
        ));
    }
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut by_handle: BTreeMap<String, DxfCadEntity> = BTreeMap::new();
    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        if let Some(ref h) = cad.handle {
            by_handle.insert(norm_handle_cadx5(h), cad);
        }
    }

    let mut out = Vec::with_capacity(handles.len());
    let mut total_m = 0.0;
    for raw_h in handles {
        let hn = norm_handle_cadx5(raw_h);
        let cad = by_handle.get(&hn).ok_or_else(|| {
            DxfError::InvalidQuery(format!("Entity handle '{raw_h}' not found in DXF"))
        })?;
        let curve = cad_entity_to_curve2d(cad).ok_or_else(|| {
            DxfError::InvalidQuery(format!(
                "Entity '{raw_h}' ({}) is not a measurable 2D curve",
                cad.entity_type
            ))
        })?;
        let m = measure_curve_metrics_2d(&curve, include_segment_breakdown)?;
        total_m += m.length_m;
        out.push(DxfCurveMeasurementEntity {
            handle: cad.handle.clone().unwrap_or_else(|| raw_h.clone()),
            entity_type: cad.entity_type.clone(),
            layer: cad.layer.clone(),
            length_m: m.length_m,
            chord_length_m: m.chord_length_m,
            sagitta_m: m.sagitta_m,
            radius_m: m.radius_m,
            sweep_angle_deg: m.sweep_angle_deg,
            is_closed: m.is_closed,
            segments: m.segments,
        });
    }

    let mut display_unit_totals = BTreeMap::new();
    display_unit_totals.insert("m".to_string(), total_m);
    display_unit_totals.insert("cm".to_string(), total_m * 100.0);
    display_unit_totals.insert("mm".to_string(), total_m * 1000.0);
    display_unit_totals.insert("ft".to_string(), total_m / 0.3048);
    display_unit_totals.insert("in".to_string(), total_m / 0.0254);

    Ok(DxfCurveMeasurementsReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        entities: out,
        total_length_m: total_m,
        display_unit_totals,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfAreaAndPerimeterReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub gross_area_m2: f64,
    pub holes_area_m2: f64,
    pub net_area_m2: f64,
    pub outer_perimeter_m: f64,
    pub total_perimeter_with_holes_m: f64,
    pub centroid_m: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed_volume_m3: Option<f64>,
    pub per_entity_breakdown: Vec<LoopAreaBreakdown2d>,
}

/// Computes net area, island subtractions, perimeters, centroid, and optional volume (`#72`).
pub fn measure_dxf_area_and_perimeter(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    outer_handles: &[String],
    inner_hole_handles: &[String],
    ad_hoc_polygon_m: Option<&[[f64; 2]]>,
    thickness_m_for_volume: Option<f64>,
) -> Result<DxfAreaAndPerimeterReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut curves_by_handle: BTreeMap<String, Curve2d> = BTreeMap::new();
    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        if let Some(ref h) = cad.handle {
            if let Some(c) = cad_entity_to_curve2d(&cad) {
                curves_by_handle.insert(norm_handle_cadx5(h), c);
            }
        }
    }
    let mut hatch_loops_by_handle: BTreeMap<String, Vec<(bool, Curve2d)>> = BTreeMap::new();
    for rh in &doc.raw_scan.model_hatches {
        if let Some(ref h) = rh.handle {
            let loops = extract_raw_hatch_boundary_loops(&rh.raw_pairs, scale);
            if !loops.is_empty() {
                hatch_loops_by_handle.insert(norm_handle_cadx5(h), loops);
            }
        }
    }

    let mut outer: Vec<(String, Curve2d)> = Vec::new();
    let mut holes: Vec<(String, Curve2d)> = Vec::new();

    if let Some(poly_pts) = ad_hoc_polygon_m {
        if poly_pts.len() < 3 {
            return Err(DxfError::InvalidQuery(
                "ad_hoc_polygon requires at least 3 XY coordinates".into(),
            ));
        }
        outer.push((
            "AD_HOC_POLYGON".to_string(),
            Curve2d::LwPolyline {
                vertices: poly_pts
                    .iter()
                    .map(|&[x, y]| Vertex2d { x, y, bulge: 0.0 })
                    .collect(),
                closed: true,
            },
        ));
    } else {
        if outer_handles.is_empty() {
            return Err(DxfError::InvalidQuery(
                "measure_area_and_perimeter requires outer_handles or ad_hoc_polygon".into(),
            ));
        }
        for raw_h in outer_handles {
            let hn = norm_handle_cadx5(raw_h);
            if let Some(c) = curves_by_handle.get(&hn) {
                outer.push((raw_h.clone(), c.clone()));
            } else if let Some(hloops) = hatch_loops_by_handle.get(&hn) {
                let mut found_ext = false;
                for (is_ext, c) in hloops {
                    if *is_ext || !found_ext {
                        outer.push((raw_h.clone(), c.clone()));
                        found_ext = true;
                    } else {
                        holes.push((format!("{raw_h}:island"), c.clone()));
                    }
                }
            } else {
                return Err(DxfError::InvalidQuery(format!(
                    "Outer closed entity '{raw_h}' not found or has no closed 2D loop"
                )));
            }
        }
    }

    for raw_h in inner_hole_handles {
        let hn = norm_handle_cadx5(raw_h);
        let c = curves_by_handle.get(&hn).ok_or_else(|| {
            DxfError::InvalidQuery(format!(
                "Inner hole entity '{raw_h}' not found or not a closed curve"
            ))
        })?;
        holes.push((raw_h.clone(), c.clone()));
    }

    let rep = measure_closed_area_and_perimeter_2d(&outer, &holes, thickness_m_for_volume)?;
    Ok(DxfAreaAndPerimeterReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        gross_area_m2: rep.gross_area_m2,
        holes_area_m2: rep.holes_area_m2,
        net_area_m2: rep.net_area_m2,
        outer_perimeter_m: rep.outer_perimeter_m,
        total_perimeter_with_holes_m: rep.total_perimeter_with_holes_m,
        centroid_m: [rep.centroid_m.x, rep.centroid_m.y],
        computed_volume_m3: rep.computed_volume_m3,
        per_entity_breakdown: rep.per_entity_breakdown,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfDistanceReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub distance_2d_m: f64,
    pub delta_x_m: f64,
    pub delta_y_m: f64,
    pub angle_in_xy_deg: f64,
    pub witness_point_a_m: [f64; 2],
    pub witness_point_b_m: [f64; 2],
    pub entities_intersect: bool,
}

/// Measures point-to-point, point-to-curve, or curve-to-curve minimum 2D clearance (`#73`).
pub fn measure_dxf_distance(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    point_1_m: Option<[f64; 2]>,
    point_2_m: Option<[f64; 2]>,
    handle_a: Option<&str>,
    handle_b: Option<&str>,
) -> Result<DxfDistanceReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let lookup_curve = |raw_h: &str| -> Result<Curve2d, DxfError> {
        let hn = norm_handle_cadx5(raw_h);
        for ent in doc.drawing.entities() {
            let cad = convert_dxf_entity(ent, scale, &tol)?;
            if cad.handle.as_deref().map(norm_handle_cadx5).as_deref() == Some(hn.as_str()) {
                return cad_entity_to_curve2d(&cad).ok_or_else(|| {
                    DxfError::InvalidQuery(format!(
                        "Entity '{raw_h}' ({}) cannot be converted to a 2D curve",
                        cad.entity_type
                    ))
                });
            }
        }
        Err(DxfError::InvalidQuery(format!(
            "Entity handle '{raw_h}' not found"
        )))
    };

    let mut c_a_opt = handle_a.map(lookup_curve).transpose()?;
    let mut c_b_opt = handle_b.map(lookup_curve).transpose()?;
    let p1 = point_1_m.map(|[x, y]| Pt2 { x, y });
    let p2 = point_2_m.map(|[x, y]| Pt2 { x, y });

    // Normalize single point + handle_b case smoothly into (p1, handle_a)
    if p1.is_some() && p2.is_none() && c_a_opt.is_none() && c_b_opt.is_some() {
        c_a_opt = c_b_opt.take();
    }
    let eff_p1 = if p1.is_none() && p2.is_some() && c_a_opt.is_some() && c_b_opt.is_none() {
        p2
    } else {
        p1
    };

    let m = measure_distance_2d(
        eff_p1,
        if eff_p1 == p2 { None } else { p2 },
        c_a_opt.as_ref(),
        c_b_opt.as_ref(),
    )?;

    Ok(DxfDistanceReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        distance_2d_m: m.distance_2d_m,
        delta_x_m: m.delta_x_m,
        delta_y_m: m.delta_y_m,
        angle_in_xy_deg: m.angle_in_xy_deg,
        witness_point_a_m: [m.witness_point_a_m.x, m.witness_point_a_m.y],
        witness_point_b_m: [m.witness_point_b_m.x, m.witness_point_b_m.y],
        entities_intersect: m.entities_intersect,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfAngleAndCurvatureReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acute_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obtuse_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ccw_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_parallel: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_perpendicular: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intersection_point_m: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center_m: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chord_length_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc_length_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sagitta_m: Option<f64>,
}

/// Measures inter-segment angles/parallelism/perpendicularity and arc/circle curvature (`#74`).
pub fn measure_dxf_angle_and_curvature(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    handle_a: &str,
    segment_index_a: Option<usize>,
    handle_b: Option<&str>,
    segment_index_b: Option<usize>,
    angular_tol_deg: f64,
) -> Result<DxfAngleAndCurvatureReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut by_handle: BTreeMap<String, Curve2d> = BTreeMap::new();
    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        if let Some(ref h) = cad.handle {
            if let Some(c) = cad_entity_to_curve2d(&cad) {
                by_handle.insert(norm_handle_cadx5(h), c);
            }
        }
    }

    let curve_a = by_handle.get(&norm_handle_cadx5(handle_a)).ok_or_else(|| {
        DxfError::InvalidQuery(format!("Entity '{handle_a}' not found or not a curve"))
    })?;
    let curve_b = if let Some(hb) = handle_b {
        Some(by_handle.get(&norm_handle_cadx5(hb)).ok_or_else(|| {
            DxfError::InvalidQuery(format!("Entity '{hb}' not found or not a curve"))
        })?)
    } else {
        None
    };

    let rep = measure_angle_and_curvature_2d(
        curve_a,
        segment_index_a,
        curve_b,
        segment_index_b,
        angular_tol_deg,
    )?;

    Ok(DxfAngleAndCurvatureReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        acute_angle_deg: rep.acute_angle_deg,
        obtuse_angle_deg: rep.obtuse_angle_deg,
        ccw_angle_deg: rep.ccw_angle_deg,
        is_parallel: rep.is_parallel,
        is_perpendicular: rep.is_perpendicular,
        intersection_point_m: rep.intersection_point_m.map(|p| [p.x, p.y]),
        radius_m: rep.radius_m,
        diameter_m: rep.diameter_m,
        center_m: rep.center_m.map(|p| [p.x, p.y]),
        sweep_angle_deg: rep.sweep_angle_deg,
        chord_length_m: rep.chord_length_m,
        arc_length_m: rep.arc_length_m,
        sagitta_m: rep.sagitta_m,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfSectionPropertiesReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    #[serde(flatten)]
    pub properties: SectionProperties2d,
}

/// Computes exact planar 2D cross-section properties ($A, P, \bar{x}, \bar{y}, I_{xx}, I_{yy}, I_{xy}, I_1, I_2, r_x, r_y, W_{\min}$) (`#75`).
pub fn measure_dxf_section_properties_2d(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    outer_handle: &str,
    inner_void_handles: &[String],
) -> Result<DxfSectionPropertiesReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut curves_by_handle: BTreeMap<String, Curve2d> = BTreeMap::new();
    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        if let Some(ref h) = cad.handle {
            if let Some(c) = cad_entity_to_curve2d(&cad) {
                curves_by_handle.insert(norm_handle_cadx5(h), c);
            }
        }
    }
    let mut hatch_loops_by_handle: BTreeMap<String, Vec<(bool, Curve2d)>> = BTreeMap::new();
    for rh in &doc.raw_scan.model_hatches {
        if let Some(ref h) = rh.handle {
            let loops = extract_raw_hatch_boundary_loops(&rh.raw_pairs, scale);
            if !loops.is_empty() {
                hatch_loops_by_handle.insert(norm_handle_cadx5(h), loops);
            }
        }
    }

    let hn_outer = norm_handle_cadx5(outer_handle);
    let mut voids: Vec<Curve2d> = Vec::new();
    let outer_curve = if let Some(c) = curves_by_handle.get(&hn_outer) {
        c.clone()
    } else if let Some(hloops) = hatch_loops_by_handle.get(&hn_outer) {
        let mut ext: Option<Curve2d> = None;
        for (is_ext, c) in hloops {
            if *is_ext && ext.is_none() {
                ext = Some(c.clone());
            } else {
                voids.push(c.clone());
            }
        }
        ext.ok_or_else(|| {
            DxfError::InvalidQuery(format!(
                "HATCH '{outer_handle}' has no reconstructible outer loop"
            ))
        })?
    } else {
        return Err(DxfError::InvalidQuery(format!(
            "Outer closed section boundary '{outer_handle}' not found or unsupported"
        )));
    };

    for vh in inner_void_handles {
        let c = curves_by_handle
            .get(&norm_handle_cadx5(vh))
            .ok_or_else(|| {
                DxfError::InvalidQuery(format!("Inner void entity '{vh}' not found or unsupported"))
            })?;
        voids.push(c.clone());
    }

    let props = compute_section_properties_2d(&outer_curve, &voids)?;
    Ok(DxfSectionPropertiesReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        properties: props,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfLayerQuantityRow {
    pub layer: String,
    pub entity_count: usize,
    pub open_curve_count: usize,
    pub closed_curve_count: usize,
    pub total_open_length_m: f64,
    pub total_closed_perimeter_m: f64,
    pub total_closed_area_m2: f64,
    pub hatch_count: usize,
    pub hatch_area_m2: f64,
    pub counts_by_type: BTreeMap<String, usize>,
    pub block_counts: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfLayerQuantitySummaryReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub include_hatches_in_area: bool,
    pub total_entities: usize,
    pub total_open_length_m: f64,
    pub total_closed_perimeter_m: f64,
    pub total_closed_area_m2: f64,
    pub total_hatch_area_m2: f64,
    pub effective_total_area_m2: f64,
    pub counts_by_type: BTreeMap<String, usize>,
    pub block_counts: BTreeMap<String, usize>,
    pub layers: Vec<DxfLayerQuantityRow>,
    pub engineering_table: EngineeringTable,
    pub warnings: Vec<String>,
}

/// Builds a validated `EngineeringTable` from per-layer takeoff rows (`#77`).
pub fn build_layer_quantity_engineering_table(
    doc_label: &str,
    rows: &[DxfLayerQuantityRow],
    include_hatches_in_area: bool,
) -> Result<EngineeringTable, DxfError> {
    let columns = vec![
        TableColumn {
            id: "layer".into(),
            name: "Layer".into(),
            data_type: TableDataType::Text,
            required: true,
        },
        TableColumn {
            id: "entity_count".into(),
            name: "Entities".into(),
            data_type: TableDataType::Integer,
            required: true,
        },
        TableColumn {
            id: "open_curve_count".into(),
            name: "Open Curves".into(),
            data_type: TableDataType::Integer,
            required: true,
        },
        TableColumn {
            id: "closed_curve_count".into(),
            name: "Closed Loops".into(),
            data_type: TableDataType::Integer,
            required: true,
        },
        TableColumn {
            id: "open_length_m".into(),
            name: "Open Length".into(),
            data_type: TableDataType::Quantity(EngineeringUnit::M),
            required: true,
        },
        TableColumn {
            id: "closed_perimeter_m".into(),
            name: "Closed Perimeter".into(),
            data_type: TableDataType::Quantity(EngineeringUnit::M),
            required: true,
        },
        TableColumn {
            id: "closed_area_m2".into(),
            name: if include_hatches_in_area {
                "Effective Area (incl. Hatch)".into()
            } else {
                "Closed Area".into()
            },
            data_type: TableDataType::Quantity(EngineeringUnit::M2),
            required: true,
        },
        TableColumn {
            id: "hatch_area_m2".into(),
            name: "Hatch Area".into(),
            data_type: TableDataType::Quantity(EngineeringUnit::M2),
            required: true,
        },
        TableColumn {
            id: "block_insert_count".into(),
            name: "Block Inserts".into(),
            data_type: TableDataType::Integer,
            required: true,
        },
    ];

    let mut table = EngineeringTable::new(TableDefinition {
        id: format!(
            "cad_takeoff_{}",
            doc_label.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        ),
        name: "CAD Layer & Entity Quantity Takeoff".into(),
        worksheet: "CAD_TAKEOFF".into(),
        columns,
        provenance: None,
    });

    for (idx, r) in rows.iter().enumerate() {
        let block_total: usize = r.block_counts.values().sum();
        let reported_area = if include_hatches_in_area {
            r.total_closed_area_m2 + r.hatch_area_m2
        } else {
            r.total_closed_area_m2
        };
        table.add_row(TableRow {
            id: format!("layer_row_{}", idx + 1),
            cells: vec![
                TableCell {
                    value: TableCellValue::Text(r.layer.clone()),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Integer(r.entity_count as i64),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Integer(r.open_curve_count as i64),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Integer(r.closed_curve_count as i64),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(r.total_open_length_m, EngineeringUnit::M)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(r.total_closed_perimeter_m, EngineeringUnit::M)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(reported_area, EngineeringUnit::M2)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Quantity(
                        QuantityValue::new(r.hatch_area_m2, EngineeringUnit::M2)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?,
                    ),
                    source: None,
                },
                TableCell {
                    value: TableCellValue::Integer(block_total as i64),
                    source: None,
                },
            ],
        });
    }

    let diags = table.validate();
    if let Some(first) = diags.first() {
        return Err(DxfError::MutationError(format!(
            "CAD quantity summary EngineeringTable failed validation: {}",
            first.message
        )));
    }
    Ok(table)
}

/// Computes single-pass layer-by-layer open lengths, closed areas/perimeters, separate HATCH areas, and block counts (`#77`).
pub fn summarize_dxf_layer_and_entity_quantities(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    layer_filter: &[String],
    bbox_m: Option<DxfBbox2>,
    include_hatches_in_area: bool,
) -> Result<DxfLayerQuantitySummaryReport, DxfError> {
    if let Some(ref b) = bbox_m {
        if !b.min_x.is_finite()
            || !b.min_y.is_finite()
            || !b.max_x.is_finite()
            || !b.max_y.is_finite()
            || b.min_x > b.max_x
            || b.min_y > b.max_y
        {
            return Err(DxfError::InvalidQuery(
                "bbox must have finite min <= max".into(),
            ));
        }
    }

    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut per_layer: BTreeMap<String, DxfLayerQuantityRow> = BTreeMap::new();
    fn ensure_layer_row<'a>(
        map: &'a mut BTreeMap<String, DxfLayerQuantityRow>,
        layer: &str,
    ) -> &'a mut DxfLayerQuantityRow {
        map.entry(layer.to_string())
            .or_insert_with(|| DxfLayerQuantityRow {
                layer: layer.to_string(),
                entity_count: 0,
                open_curve_count: 0,
                closed_curve_count: 0,
                total_open_length_m: 0.0,
                total_closed_perimeter_m: 0.0,
                total_closed_area_m2: 0.0,
                hatch_count: 0,
                hatch_area_m2: 0.0,
                counts_by_type: BTreeMap::new(),
                block_counts: BTreeMap::new(),
            })
    }

    let mut warnings = Vec::new();
    let mut total_entities = 0usize;
    let mut grand_open_len = 0.0;
    let mut grand_closed_perim = 0.0;
    let mut grand_closed_area = 0.0;
    let mut grand_hatch_area = 0.0;
    let mut grand_types: BTreeMap<String, usize> = BTreeMap::new();
    let mut grand_blocks: BTreeMap<String, usize> = BTreeMap::new();

    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        if !layer_matches_filter_cadx5(&cad.layer, layer_filter) {
            continue;
        }
        if let Some(ref b) = bbox_m {
            if let Some(ref eb) = cad.bbox {
                if eb.max.x.value() < b.min_x - 1e-9
                    || eb.min.x.value() > b.max_x + 1e-9
                    || eb.max.y.value() < b.min_y - 1e-9
                    || eb.min.y.value() > b.max_y + 1e-9
                {
                    continue;
                }
            }
        }

        total_entities += 1;
        *grand_types.entry(cad.entity_type.clone()).or_insert(0) += 1;
        let row = ensure_layer_row(&mut per_layer, &cad.layer);
        row.entity_count += 1;
        *row.counts_by_type
            .entry(cad.entity_type.clone())
            .or_insert(0) += 1;

        if let DxfCadEntityKind::Insert {
            ref block_name,
            column_count,
            row_count,
            ..
        } = cad.kind
        {
            let copies = (column_count.max(1) as usize) * (row_count.max(1) as usize);
            *row.block_counts.entry(block_name.clone()).or_insert(0) += copies;
            *grand_blocks.entry(block_name.clone()).or_insert(0) += copies;
            continue;
        }

        if let Some(curve) = cad_entity_to_curve2d(&cad) {
            if matches!(curve, Curve2d::Ray { .. } | Curve2d::XLine { .. }) {
                continue;
            }
            if let Ok(cm) = measure_curve_metrics_2d(&curve, false) {
                if cm.is_closed {
                    if let Ok((area, perim, _)) = measure_single_closed_loop_2d(&curve) {
                        row.closed_curve_count += 1;
                        row.total_closed_area_m2 += area;
                        row.total_closed_perimeter_m += perim;
                        grand_closed_area += area;
                        grand_closed_perim += perim;
                    } else {
                        row.open_curve_count += 1;
                        row.total_open_length_m += cm.length_m;
                        grand_open_len += cm.length_m;
                    }
                } else {
                    row.open_curve_count += 1;
                    row.total_open_length_m += cm.length_m;
                    grand_open_len += cm.length_m;
                }
            }
        }
    }

    for rh in &doc.raw_scan.model_hatches {
        if !layer_matches_filter_cadx5(&rh.layer, layer_filter) {
            continue;
        }
        let cad_h = convert_raw_hatch(rh, scale, &tol)?;
        if let Some(ref b) = bbox_m {
            if let Some(ref eb) = cad_h.bbox {
                if eb.max.x.value() < b.min_x - 1e-9
                    || eb.min.x.value() > b.max_x + 1e-9
                    || eb.max.y.value() < b.min_y - 1e-9
                    || eb.min.y.value() > b.max_y + 1e-9
                {
                    continue;
                }
            }
        }
        total_entities += 1;
        *grand_types.entry("HATCH".to_string()).or_insert(0) += 1;
        let row = ensure_layer_row(&mut per_layer, &rh.layer);
        row.entity_count += 1;
        *row.counts_by_type.entry("HATCH".to_string()).or_insert(0) += 1;
        row.hatch_count += 1;

        let loops = extract_raw_hatch_boundary_loops(&rh.raw_pairs, scale);
        if loops.is_empty() {
            warnings.push(format!(
                "HATCH {:?} on layer '{}' has no offline reconstructible boundary loop; area=0 in DXF mode",
                rh.handle, rh.layer
            ));
        } else {
            let mut ext_area = 0.0;
            let mut hole_area = 0.0;
            for (is_ext, c) in &loops {
                if let Ok((a, _, _)) = measure_single_closed_loop_2d(c) {
                    if *is_ext || ext_area == 0.0 {
                        ext_area += a;
                    } else {
                        hole_area += a;
                    }
                }
            }
            let h_area = (ext_area - hole_area).max(0.0);
            row.hatch_area_m2 += h_area;
            grand_hatch_area += h_area;
        }
    }

    let layers: Vec<DxfLayerQuantityRow> = per_layer.into_values().collect();
    let table =
        build_layer_quantity_engineering_table(&doc.fingerprint, &layers, include_hatches_in_area)?;
    let effective_total_area_m2 = if include_hatches_in_area {
        grand_closed_area + grand_hatch_area
    } else {
        grand_closed_area
    };

    Ok(DxfLayerQuantitySummaryReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        include_hatches_in_area,
        total_entities,
        total_open_length_m: grand_open_len,
        total_closed_perimeter_m: grand_closed_perim,
        total_closed_area_m2: grand_closed_area,
        total_hatch_area_m2: grand_hatch_area,
        effective_total_area_m2,
        counts_by_type: grand_types,
        block_counts: grand_blocks,
        layers,
        engineering_table: table,
        warnings,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParsedCalloutQuantity {
    Area {
        area_m2: f64,
    },
    RectangularSection {
        width_m: f64,
        height_m: f64,
        expected_area_m2: f64,
    },
    Length {
        length_m: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfAnnotationCrosscheckMatch {
    pub annotation_handle: String,
    pub annotation_layer: String,
    pub raw_text: String,
    pub callout_kind: String,
    pub parsed_value: f64,
    pub measured_value: f64,
    pub unit: String,
    pub geometry_handle: String,
    pub delta: f64,
    pub rel_error: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfAnnotationCrosscheckDiscrepancy {
    pub annotation_handle: String,
    pub annotation_layer: String,
    pub raw_text: String,
    pub callout_kind: String,
    pub parsed_value: f64,
    pub measured_value: f64,
    pub unit: String,
    pub geometry_handle: String,
    pub delta: f64,
    pub rel_error: f64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfUnboundAnnotation {
    pub annotation_handle: String,
    pub annotation_layer: String,
    pub raw_text: String,
    pub location_m: [f64; 2],
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfAnnotationCrosscheckReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub total_checked_annotations: usize,
    pub verified_matches_count: usize,
    pub skipped_non_quantity_texts_count: usize,
    pub verified_matches: Vec<DxfAnnotationCrosscheckMatch>,
    pub discrepancies: Vec<DxfAnnotationCrosscheckDiscrepancy>,
    pub unbound_annotations: Vec<DxfUnboundAnnotation>,
    pub is_clean: bool,
}

fn normalize_decimal_commas(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    for i in 0..chars.len() {
        if chars[i] == ','
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_ascii_digit()
            && chars[i + 1].is_ascii_digit()
        {
            out.push('.');
        } else {
            out.push(chars[i]);
        }
    }
    out
}

fn read_leading_number(s: &str) -> Option<(f64, &str)> {
    let trimmed = s.trim_start();
    let mut end = 0usize;
    let mut has_digit = false;
    let mut seen_dot = false;
    for (idx, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() {
            has_digit = true;
            end = idx + ch.len_utf8();
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
            end = idx + 1;
        } else {
            break;
        }
    }
    if !has_digit {
        return None;
    }
    let val = trimmed[..end]
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())?;
    Some((val, &trimmed[end..]))
}

/// Parses structured engineering callouts (`24.5 m²`, `A=24.5 m2`, `300x500 mm`, `L=4.50 m`) without guessing.
pub fn parse_engineering_callout_text(raw: &str) -> Option<ParsedCalloutQuantity> {
    let clean = normalize_decimal_commas(&strip_mtext_formatting(raw));
    let lower = clean.to_ascii_lowercase();

    // 1. Explicit area expressions: "<num> m2 / m² / cm2 / mm2 / sqm" or "A=..." / "Alan=..."
    let bytes = lower.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some((v1, rest1)) = read_leading_number(&lower[i..]) {
                let r1 = rest1.trim_start();
                if r1.starts_with("m²") || r1.starts_with("m2") || r1.starts_with("sqm") {
                    return Some(ParsedCalloutQuantity::Area { area_m2: v1 });
                }
                if r1.starts_with("cm²") || r1.starts_with("cm2") {
                    return Some(ParsedCalloutQuantity::Area { area_m2: v1 * 1e-4 });
                }
                if r1.starts_with("mm²") || r1.starts_with("mm2") {
                    return Some(ParsedCalloutQuantity::Area { area_m2: v1 * 1e-6 });
                }
            }
        }
    }

    // 2. Explicit length callouts: "L=..." or "L = ..."
    if let Some(pos) = lower.find("l=").or_else(|| lower.find("l =")) {
        let after = lower[pos..].split_once('=').map(|(_, r)| r).unwrap_or("");
        if let Some((val, rest)) = read_leading_number(after) {
            let unit_rest = rest.trim_start();
            let len_m = if unit_rest.starts_with("mm") {
                val * 0.001
            } else if unit_rest.starts_with("cm") {
                val * 0.01
            } else {
                val
            };
            return Some(ParsedCalloutQuantity::Length { length_m: len_m });
        }
    }

    // 3. Rectangular section callouts: "<w> x <h> [mm|cm|m]"
    for i in 0..bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some((w_raw, rest_w)) = read_leading_number(&lower[i..]) {
                let sep = rest_w.trim_start();
                let after_sep = if let Some(r) = sep.strip_prefix('x') {
                    r
                } else if let Some(r) = sep.strip_prefix('×') {
                    r
                } else if let Some(r) = sep.strip_prefix('*') {
                    r
                } else {
                    continue;
                };
                if let Some((h_raw, rest_h)) = read_leading_number(after_sep) {
                    let u = rest_h.trim_start();
                    let factor = if u.starts_with("mm") {
                        0.001
                    } else if u.starts_with("cm") {
                        0.01
                    } else if u.starts_with("m") && !u[1..].starts_with(char::is_alphabetic) {
                        1.0
                    } else if w_raw >= 100.0 && h_raw >= 100.0 {
                        0.001
                    } else if w_raw >= 10.0 && h_raw >= 10.0 {
                        0.01
                    } else {
                        1.0
                    };
                    let width_m = w_raw * factor;
                    let height_m = h_raw * factor;
                    return Some(ParsedCalloutQuantity::RectangularSection {
                        width_m,
                        height_m,
                        expected_area_m2: width_m * height_m,
                    });
                }
            }
        }
    }

    // 4. Standalone area label ("A = 24.5", "Alan = 24.5")
    for prefix in ["alan=", "alan =", "area=", "area =", "a=", "a ="] {
        if let Some(pos) = lower.find(prefix) {
            if let Some((val, _)) = read_leading_number(&lower[pos + prefix.len()..]) {
                return Some(ParsedCalloutQuantity::Area { area_m2: val });
            }
        }
    }

    // 5. Standalone explicit length "<num> mm / cm / m"
    for i in 0..bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some((val, rest)) = read_leading_number(&lower[i..]) {
                let r = rest.trim_start();
                if r.starts_with("mm") {
                    return Some(ParsedCalloutQuantity::Length {
                        length_m: val * 0.001,
                    });
                }
                if r.starts_with("cm") {
                    return Some(ParsedCalloutQuantity::Length {
                        length_m: val * 0.01,
                    });
                }
                if r.starts_with('m') && !r[1..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
                    return Some(ParsedCalloutQuantity::Length { length_m: val });
                }
            }
        }
    }

    None
}

fn looks_like_malformed_quantity_callout(raw: &str) -> bool {
    let lower = strip_mtext_formatting(raw).to_ascii_lowercase();
    (lower.contains("m2")
        || lower.contains("m²")
        || lower.contains("l=")
        || lower.contains("area="))
        && !lower.chars().any(|c| c.is_ascii_digit())
}

/// Cross-checks engineering text/MTEXT/DIMENSION callouts against underlying DXF 2D geometry (`#78`).
#[allow(clippy::too_many_arguments)]
pub fn crosscheck_dxf_annotations_and_quantities(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    annotation_layer_filter: &[String],
    geometry_layer_filter: &[String],
    area_rel_tolerance: f64,
    length_abs_tolerance_m: f64,
    max_search_radius_m: f64,
) -> Result<DxfAnnotationCrosscheckReport, DxfError> {
    if !area_rel_tolerance.is_finite() || area_rel_tolerance <= 0.0 {
        return Err(DxfError::InvalidQuery(
            "area_rel_tolerance must be finite and > 0".into(),
        ));
    }
    if !length_abs_tolerance_m.is_finite() || length_abs_tolerance_m <= 0.0 {
        return Err(DxfError::InvalidQuery(
            "length_abs_tolerance_m must be finite and > 0".into(),
        ));
    }
    if !max_search_radius_m.is_finite() || max_search_radius_m <= 0.0 {
        return Err(DxfError::InvalidQuery(
            "max_search_radius_m must be finite and > 0".into(),
        ));
    }

    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    struct ClosedLoopGeom {
        handle: String,
        curve: Curve2d,
        area_m2: f64,
        centroid: Pt2,
        samples: Vec<Pt2>,
        bbox_wh: (f64, f64),
    }

    struct OpenCurveGeom {
        handle: String,
        curve: Curve2d,
        length_m: f64,
    }

    struct AnnotCandidate {
        handle: String,
        layer: String,
        raw_text: String,
        location: Pt2,
        dim_actual_m: Option<f64>,
    }

    let mut closed_loops: Vec<ClosedLoopGeom> = Vec::new();
    let mut open_curves: Vec<OpenCurveGeom> = Vec::new();
    let mut annots: Vec<AnnotCandidate> = Vec::new();

    for ent in doc.drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        let handle = cad.handle.clone().unwrap_or_default();

        if layer_matches_filter_cadx5(&cad.layer, annotation_layer_filter) {
            match &cad.kind {
                DxfCadEntityKind::Text {
                    value, location, ..
                } => {
                    annots.push(AnnotCandidate {
                        handle: handle.clone(),
                        layer: cad.layer.clone(),
                        raw_text: value.clone(),
                        location: Pt2 {
                            x: location.x.value(),
                            y: location.y.value(),
                        },
                        dim_actual_m: None,
                    });
                }
                DxfCadEntityKind::MText {
                    plain_text,
                    raw_text,
                    insertion_point,
                    ..
                } => {
                    let txt = if plain_text.is_empty() {
                        strip_mtext_formatting(raw_text)
                    } else {
                        plain_text.clone()
                    };
                    annots.push(AnnotCandidate {
                        handle: handle.clone(),
                        layer: cad.layer.clone(),
                        raw_text: txt,
                        location: Pt2 {
                            x: insertion_point.x.value(),
                            y: insertion_point.y.value(),
                        },
                        dim_actual_m: None,
                    });
                }
                DxfCadEntityKind::Dimension {
                    actual_measurement,
                    override_text: Some(ov),
                    is_text_overridden,
                    text_mid_point,
                    ..
                } if *is_text_overridden && !ov.trim().is_empty() => {
                    annots.push(AnnotCandidate {
                        handle: handle.clone(),
                        layer: cad.layer.clone(),
                        raw_text: ov.clone(),
                        location: Pt2 {
                            x: text_mid_point.x.value(),
                            y: text_mid_point.y.value(),
                        },
                        dim_actual_m: Some(*actual_measurement),
                    });
                }
                _ => {}
            }
        }

        if layer_matches_filter_cadx5(&cad.layer, geometry_layer_filter) {
            if let Some(curve) = cad_entity_to_curve2d(&cad) {
                if let Ok(cm) = measure_curve_metrics_2d(&curve, false) {
                    open_curves.push(OpenCurveGeom {
                        handle: handle.clone(),
                        curve: curve.clone(),
                        length_m: cm.length_m,
                    });
                    if cm.is_closed {
                        if let Ok((area, _, centroid)) = measure_single_closed_loop_2d(&curve) {
                            let samples = match &curve {
                                Curve2d::LwPolyline { vertices, .. } => {
                                    vertices.iter().map(|v| Pt2 { x: v.x, y: v.y }).collect()
                                }
                                Curve2d::Circle { center, radius } => (0..32)
                                    .map(|k| {
                                        let a = (k as f64) * std::f64::consts::TAU / 32.0;
                                        Pt2 {
                                            x: center.x + radius * a.cos(),
                                            y: center.y + radius * a.sin(),
                                        }
                                    })
                                    .collect(),
                                _ => vec![centroid],
                            };
                            let (mut min_x, mut min_y, mut max_x, mut max_y) = (
                                f64::INFINITY,
                                f64::INFINITY,
                                f64::NEG_INFINITY,
                                f64::NEG_INFINITY,
                            );
                            for s in &samples {
                                min_x = min_x.min(s.x);
                                min_y = min_y.min(s.y);
                                max_x = max_x.max(s.x);
                                max_y = max_y.max(s.y);
                            }
                            closed_loops.push(ClosedLoopGeom {
                                handle,
                                curve,
                                area_m2: area,
                                centroid,
                                samples,
                                bbox_wh: ((max_x - min_x).abs(), (max_y - min_y).abs()),
                            });
                        }
                    }
                }
            }
        }
    }

    let mut total_checked = 0usize;
    let mut skipped_non_quantity = 0usize;
    let mut verified_matches = Vec::new();
    let mut discrepancies = Vec::new();
    let mut unbound = Vec::new();

    for ann in annots {
        let parsed = parse_engineering_callout_text(&ann.raw_text);
        let parsed = match parsed {
            Some(p) => p,
            None => {
                // If overridden dimension has numeric value without suffix, treat as length in meters
                if ann.dim_actual_m.is_some() {
                    if let Some((num, _)) =
                        read_leading_number(&normalize_decimal_commas(&ann.raw_text))
                    {
                        ParsedCalloutQuantity::Length { length_m: num }
                    } else if looks_like_malformed_quantity_callout(&ann.raw_text) {
                        total_checked += 1;
                        unbound.push(DxfUnboundAnnotation {
                            annotation_handle: ann.handle,
                            annotation_layer: ann.layer,
                            raw_text: ann.raw_text,
                            location_m: [ann.location.x, ann.location.y],
                            reason:
                                "Overridden DIMENSION text cannot be parsed as a numeric quantity"
                                    .into(),
                        });
                        continue;
                    } else {
                        skipped_non_quantity += 1;
                        continue;
                    }
                } else if looks_like_malformed_quantity_callout(&ann.raw_text) {
                    total_checked += 1;
                    unbound.push(DxfUnboundAnnotation {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        location_m: [ann.location.x, ann.location.y],
                        reason:
                            "Malformed engineering quantity callout with no valid numeric magnitude"
                                .into(),
                    });
                    continue;
                } else {
                    skipped_non_quantity += 1;
                    continue;
                }
            }
        };

        total_checked += 1;

        match parsed {
            ParsedCalloutQuantity::Area { area_m2 } => {
                let mut containing: Vec<&ClosedLoopGeom> = closed_loops
                    .iter()
                    .filter(|l| {
                        l.samples.len() >= 3 && point_in_polygon_2d(ann.location, &l.samples, 1e-6)
                    })
                    .collect();
                containing.sort_by(|a, b| a.area_m2.total_cmp(&b.area_m2));

                let matched_loop = if let Some(inner_most) = containing.first() {
                    Some(*inner_most)
                } else {
                    closed_loops
                        .iter()
                        .filter_map(|l| {
                            let d = closest_point_on_curve_2d(&l.curve, ann.location)
                                .map(|cp| ann.location.dist(cp))
                                .unwrap_or_else(|_| ann.location.dist(l.centroid));
                            (d <= max_search_radius_m).then_some((d, l))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, l)| l)
                };

                let Some(geom) = matched_loop else {
                    unbound.push(DxfUnboundAnnotation {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        location_m: [ann.location.x, ann.location.y],
                        reason: format!(
                            "No enclosing or nearby closed polygon within {max_search_radius_m} m for area callout"
                        ),
                    });
                    continue;
                };

                let delta = (area_m2 - geom.area_m2).abs();
                let rel = delta / geom.area_m2.abs().max(1e-9);
                if rel <= area_rel_tolerance {
                    verified_matches.push(DxfAnnotationCrosscheckMatch {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        callout_kind: "enclosed_area".into(),
                        parsed_value: area_m2,
                        measured_value: geom.area_m2,
                        unit: "m2".into(),
                        geometry_handle: geom.handle.clone(),
                        delta,
                        rel_error: rel,
                    });
                } else {
                    discrepancies.push(DxfAnnotationCrosscheckDiscrepancy {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        callout_kind: "enclosed_area".into(),
                        parsed_value: area_m2,
                        measured_value: geom.area_m2,
                        unit: "m2".into(),
                        geometry_handle: geom.handle.clone(),
                        delta,
                        rel_error: rel,
                        reason: format!(
                            "Callout area {:.4} m2 differs from measured polygon area {:.4} m2 (rel={:.2}% > {:.2}%)",
                            area_m2,
                            geom.area_m2,
                            rel * 100.0,
                            area_rel_tolerance * 100.0
                        ),
                    });
                }
            }
            ParsedCalloutQuantity::RectangularSection {
                width_m,
                height_m,
                expected_area_m2,
            } => {
                let mut containing: Vec<&ClosedLoopGeom> = closed_loops
                    .iter()
                    .filter(|l| {
                        l.samples.len() >= 3 && point_in_polygon_2d(ann.location, &l.samples, 1e-6)
                    })
                    .collect();
                containing.sort_by(|a, b| a.area_m2.total_cmp(&b.area_m2));

                let matched_loop = if let Some(inner_most) = containing.first() {
                    Some(*inner_most)
                } else {
                    closed_loops
                        .iter()
                        .filter_map(|l| {
                            let d = closest_point_on_curve_2d(&l.curve, ann.location)
                                .map(|cp| ann.location.dist(cp))
                                .unwrap_or_else(|_| ann.location.dist(l.centroid));
                            (d <= max_search_radius_m).then_some((d, l))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, l)| l)
                };

                let Some(geom) = matched_loop else {
                    unbound.push(DxfUnboundAnnotation {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        location_m: [ann.location.x, ann.location.y],
                        reason: format!(
                            "No enclosing or nearby rectangular section boundary within {max_search_radius_m} m"
                        ),
                    });
                    continue;
                };

                let delta = (expected_area_m2 - geom.area_m2).abs();
                let rel = delta / geom.area_m2.abs().max(1e-9);
                let (e_min, e_max) = (width_m.min(height_m), width_m.max(height_m));
                let (g_min, g_max) = (
                    geom.bbox_wh.0.min(geom.bbox_wh.1),
                    geom.bbox_wh.0.max(geom.bbox_wh.1),
                );
                let dims_match = (e_min - g_min).abs() <= length_abs_tolerance_m
                    && (e_max - g_max).abs() <= length_abs_tolerance_m;
                if rel <= area_rel_tolerance && dims_match {
                    verified_matches.push(DxfAnnotationCrosscheckMatch {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        callout_kind: "rectangular_section".into(),
                        parsed_value: expected_area_m2,
                        measured_value: geom.area_m2,
                        unit: "m2".into(),
                        geometry_handle: geom.handle.clone(),
                        delta,
                        rel_error: rel,
                    });
                } else {
                    discrepancies.push(DxfAnnotationCrosscheckDiscrepancy {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        callout_kind: "rectangular_section".into(),
                        parsed_value: expected_area_m2,
                        measured_value: geom.area_m2,
                        unit: "m2".into(),
                        geometry_handle: geom.handle.clone(),
                        delta,
                        rel_error: rel,
                        reason: format!(
                            "Section callout {:.3}x{:.3} m (A={:.4} m2) disagrees with geometry bbox {:.3}x{:.3} m (A={:.4} m2)",
                            width_m, height_m, expected_area_m2, geom.bbox_wh.0, geom.bbox_wh.1, geom.area_m2
                        ),
                    });
                }
            }
            ParsedCalloutQuantity::Length { length_m } => {
                if let Some(dim_actual) = ann.dim_actual_m {
                    let delta = (length_m - dim_actual).abs();
                    let rel = delta / dim_actual.abs().max(1e-9);
                    if delta <= length_abs_tolerance_m {
                        verified_matches.push(DxfAnnotationCrosscheckMatch {
                            annotation_handle: ann.handle.clone(),
                            annotation_layer: ann.layer,
                            raw_text: ann.raw_text,
                            callout_kind: "dimension_override".into(),
                            parsed_value: length_m,
                            measured_value: dim_actual,
                            unit: "m".into(),
                            geometry_handle: ann.handle,
                            delta,
                            rel_error: rel,
                        });
                    } else {
                        discrepancies.push(DxfAnnotationCrosscheckDiscrepancy {
                            annotation_handle: ann.handle.clone(),
                            annotation_layer: ann.layer,
                            raw_text: ann.raw_text,
                            callout_kind: "dimension_override".into(),
                            parsed_value: length_m,
                            measured_value: dim_actual,
                            unit: "m".into(),
                            geometry_handle: ann.handle,
                            delta,
                            rel_error: rel,
                            reason: format!(
                                "Overridden DIMENSION text {:.4} m disagrees with actual associated dimension {:.4} m (delta={:.4} m > {:.4} m)",
                                length_m, dim_actual, delta, length_abs_tolerance_m
                            ),
                        });
                    }
                    continue;
                }

                let nearest = open_curves
                    .iter()
                    .filter_map(|c| {
                        closest_point_on_curve_2d(&c.curve, ann.location)
                            .ok()
                            .and_then(|cp| {
                                let d = ann.location.dist(cp);
                                (d <= max_search_radius_m).then_some((d, c))
                            })
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));

                let Some((_, geom)) = nearest else {
                    unbound.push(DxfUnboundAnnotation {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        location_m: [ann.location.x, ann.location.y],
                        reason: format!(
                            "No nearby curve within {max_search_radius_m} m for length callout"
                        ),
                    });
                    continue;
                };

                let delta = (length_m - geom.length_m).abs();
                let rel = delta / geom.length_m.abs().max(1e-9);
                if delta <= length_abs_tolerance_m {
                    verified_matches.push(DxfAnnotationCrosscheckMatch {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        callout_kind: "length".into(),
                        parsed_value: length_m,
                        measured_value: geom.length_m,
                        unit: "m".into(),
                        geometry_handle: geom.handle.clone(),
                        delta,
                        rel_error: rel,
                    });
                } else {
                    discrepancies.push(DxfAnnotationCrosscheckDiscrepancy {
                        annotation_handle: ann.handle,
                        annotation_layer: ann.layer,
                        raw_text: ann.raw_text,
                        callout_kind: "length".into(),
                        parsed_value: length_m,
                        measured_value: geom.length_m,
                        unit: "m".into(),
                        geometry_handle: geom.handle.clone(),
                        delta,
                        rel_error: rel,
                        reason: format!(
                            "Callout length {:.4} m differs from nearest curve length {:.4} m (delta={:.4} m > {:.4} m)",
                            length_m, geom.length_m, delta, length_abs_tolerance_m
                        ),
                    });
                }
            }
        }
    }

    let verified_matches_count = verified_matches.len();
    let is_clean = discrepancies.is_empty() && unbound.is_empty();

    Ok(DxfAnnotationCrosscheckReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        total_checked_annotations: total_checked,
        verified_matches_count,
        skipped_non_quantity_texts_count: skipped_non_quantity,
        verified_matches,
        discrepancies,
        unbound_annotations: unbound,
        is_clean,
    })
}

// ============================================================================
// CAD-X6 (#79, #80, #81, #83): Preflight QA, Standards/ByLayer, Dimension Truth & Revision Diff
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QaCoverageStatus {
    CheckedPassed,
    CheckedFailed,
    NotChecked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QaCoverageLane {
    pub lane: String,
    pub status: QaCoverageStatus,
    pub inspected_count: usize,
    pub issue_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QaPreflightIssue {
    pub lane: String,
    pub severity: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfPreflightReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub insunits_raw: String,
    pub total_modelspace_entities: usize,
    pub total_paperspace_entities: usize,
    pub block_definition_count: usize,
    pub unresolved_xref_count: usize,
    pub cyclic_block_count: usize,
    pub unsupported_blocking_count: usize,
    pub proxy_or_raw_preserved_count: usize,
    pub unlocked_viewport_count: usize,
    pub empty_viewport_count: usize,
    pub spatial_outlier_count: usize,
    pub missing_titleblock_tags: Vec<String>,
    pub qa_coverage: Vec<QaCoverageLane>,
    pub issues: Vec<QaPreflightIssue>,
    pub is_ready: bool,
    pub warnings: Vec<String>,
}

fn preflight_sorted_median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut s = values.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let mid = s.len() / 2;
    if s.len().is_multiple_of(2) {
        0.5 * (s[mid - 1] + s[mid])
    } else {
        s[mid]
    }
}

/// #79: Comprehensive non-mutating drawing preflight & completeness audit with explicit `qa_coverage`.
pub fn audit_dxf_drawing_preflight_and_completeness(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    required_titleblock_tags: &[String],
    titleblock_block_pattern: Option<&str>,
    limit: usize,
) -> Result<DxfPreflightReport, DxfError> {
    let path_ref = path.as_ref();
    let doc = load_dxf_document(path_ref)?;
    let insunits_raw = format!("{:?}", doc.drawing.header.default_drawing_units);
    let tol = cemp_geometry::GeometricTolerance::default();

    let mut issues: Vec<QaPreflightIssue> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut coverage: Vec<QaCoverageLane> = Vec::new();

    // 1. Units lane (never aborts preflight if unitless; records issue cleanly).
    let (source_units, scale, units_status, units_reason) =
        match resolve_drawing_units(&doc.drawing, unit_override) {
            Ok((u, s)) => {
                if matches!(
                    doc.drawing.header.default_drawing_units,
                    dxf::enums::Units::Unitless
                ) {
                    let msg = format!(
                        "$INSUNITS is Unitless; caller provided explicit unit_override={u:?}"
                    );
                    warnings.push(msg.clone());
                    issues.push(QaPreflightIssue {
                        lane: "drawing_units".into(),
                        severity: "warning".into(),
                        code: "UNITLESS_INSUNITS_OVERRIDDEN".into(),
                        handle: None,
                        layer: None,
                        message: msg.clone(),
                    });
                }
                (u, s, QaCoverageStatus::CheckedPassed, None)
            }
            Err(DxfError::UnitlessDrawingWithoutOverride) => {
                let msg =
                    "Drawing header $INSUNITS is Unitless (0) and no unit_override was specified"
                        .to_string();
                issues.push(QaPreflightIssue {
                    lane: "drawing_units".into(),
                    severity: "error".into(),
                    code: "UNITLESS_INSUNITS_UNSET".into(),
                    handle: None,
                    layer: None,
                    message: msg.clone(),
                });
                (
                    DxfDrawingUnits::Unitless,
                    1.0,
                    QaCoverageStatus::CheckedFailed,
                    Some(msg),
                )
            }
            Err(e) => return Err(e),
        };
    coverage.push(QaCoverageLane {
        lane: "drawing_units".into(),
        status: units_status,
        inspected_count: 1,
        issue_count: if units_status == QaCoverageStatus::CheckedFailed {
            1
        } else {
            0
        },
        reason: units_reason,
    });

    // 2 & 3. XREFs and Cyclic block definitions.
    let all_blocks = extract_block_definitions(&doc.drawing, &doc.raw_scan, scale, &tol, true)?;
    let mut unresolved_xref_count = 0usize;
    let mut xref_inspected = 0usize;
    let base_dir = path_ref.parent();
    for b in &all_blocks {
        if !b.is_xref {
            continue;
        }
        xref_inspected += 1;
        let resolved_ok = if let Some(ref xp) = b.xref_path {
            let trimmed = xp.trim();
            if trimmed.is_empty() {
                false
            } else {
                let p = Path::new(trimmed);
                if p.is_absolute() {
                    p.is_file()
                } else {
                    !p.components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                        && base_dir.is_some_and(|dir| dir.join(p).is_file())
                }
            }
        } else {
            false
        };
        if !resolved_ok {
            unresolved_xref_count += 1;
            issues.push(QaPreflightIssue {
                lane: "external_references_xrefs".into(),
                severity: "error".into(),
                code: "UNRESOLVED_XREF".into(),
                handle: None,
                layer: Some(b.layer.clone()),
                message: format!(
                    "Block '{}' is an XREF with unresolved or missing external path '{}'.",
                    b.name,
                    b.xref_path.as_deref().unwrap_or("<empty>")
                ),
            });
        }
    }
    coverage.push(QaCoverageLane {
        lane: "external_references_xrefs".into(),
        status: if unresolved_xref_count > 0 {
            QaCoverageStatus::CheckedFailed
        } else {
            QaCoverageStatus::CheckedPassed
        },
        inspected_count: xref_inspected,
        issue_count: unresolved_xref_count,
        reason: None,
    });

    let mut cyclic_chains: Vec<Vec<String>> = Vec::new();
    for b in &all_blocks {
        if let Err(DxfError::CyclicBlockReference { cycle_path }) =
            expand_block_hierarchy_checked(&all_blocks, &b.name, 64)
        {
            if !cyclic_chains.contains(&cycle_path) {
                cyclic_chains.push(cycle_path.clone());
                issues.push(QaPreflightIssue {
                    lane: "block_definition_cycles".into(),
                    severity: "error".into(),
                    code: "CYCLIC_BLOCK_REFERENCE".into(),
                    handle: None,
                    layer: Some(b.layer.clone()),
                    message: format!("Cyclic block definition chain detected: {cycle_path:?}"),
                });
            }
        }
    }
    let cyclic_block_count = cyclic_chains.len();
    coverage.push(QaCoverageLane {
        lane: "block_definition_cycles".into(),
        status: if cyclic_block_count > 0 {
            QaCoverageStatus::CheckedFailed
        } else {
            QaCoverageStatus::CheckedPassed
        },
        inspected_count: all_blocks.len(),
        issue_count: cyclic_block_count,
        reason: None,
    });

    // 4. Unsupported / Proxy entities.
    let unsupported_blocking_count = doc.raw_scan.preservation.unsupported_blocking_count;
    let mut proxy_or_raw_preserved_count = 0usize;
    let mut unsupported_issues = 0usize;
    for raw in doc
        .raw_scan
        .model_unsupported
        .iter()
        .chain(doc.raw_scan.block_unsupported.values().flatten())
    {
        if raw.entity_type.eq_ignore_ascii_case("HATCH") {
            continue;
        }
        proxy_or_raw_preserved_count += 1;
        let upper = raw.entity_type.to_ascii_uppercase();
        let is_proxy = upper.contains("PROXY")
            || upper.contains("ZOMBIE")
            || upper.contains("3DSOLID")
            || upper.contains("BODY")
            || upper.contains("SURFACE");
        let sev = if is_proxy || unsupported_blocking_count > 0 {
            "error"
        } else {
            "warning"
        };
        unsupported_issues += 1;
        issues.push(QaPreflightIssue {
            lane: "unsupported_or_proxy_entities".into(),
            severity: sev.into(),
            code: if upper.contains("PROXY") {
                "PROXY_ENTITY_DETECTED".into()
            } else {
                "UNSUPPORTED_RAW_ENTITY".into()
            },
            handle: raw.handle.clone(),
            layer: Some(raw.layer.clone()),
            message: format!(
                "Encountered '{}' entity (handle={}, layer='{}') outside structured CAD schema.",
                raw.entity_type,
                raw.handle.as_deref().unwrap_or("<none>"),
                raw.layer
            ),
        });
    }
    coverage.push(QaCoverageLane {
        lane: "unsupported_or_proxy_entities".into(),
        status: if unsupported_issues > 0 || unsupported_blocking_count > 0 {
            QaCoverageStatus::CheckedFailed
        } else {
            QaCoverageStatus::CheckedPassed
        },
        inspected_count: doc.raw_scan.preservation.total_encountered_entities,
        issue_count: unsupported_issues.max(unsupported_blocking_count),
        reason: None,
    });

    // 5. PaperSpace Viewports + entity counts + 6. Spatial Extents + Outliers + 7. Titleblock tags.
    let mut total_modelspace_entities = 0usize;
    let mut total_paperspace_entities = 0usize;
    struct PreflightEntGeom {
        handle: String,
        entity_type: String,
        layer: String,
        bbox: DxfBbox2,
        centroid: [f64; 2],
    }
    struct PreflightInsertRecord {
        block_name: String,
        attrs: Vec<(String, String)>,
    }
    let mut geom_records: Vec<PreflightEntGeom> = Vec::new();
    let mut extreme_outliers = 0usize;
    let mut insert_records: Vec<PreflightInsertRecord> = Vec::new();

    for e in doc.drawing.entities() {
        if e.common.is_in_paper_space {
            total_paperspace_entities += 1;
        } else {
            total_modelspace_entities += 1;
        }
        let cad = convert_dxf_entity(e, scale, &tol)?;
        let handle_str = cad.handle.clone().unwrap_or_default();
        if let DxfCadEntityKind::Insert {
            ref block_name,
            ref attributes,
            ..
        } = cad.kind
        {
            let attrs = attributes
                .iter()
                .map(|a| (a.tag.clone(), a.value.clone()))
                .collect();
            insert_records.push(PreflightInsertRecord {
                block_name: block_name.clone(),
                attrs,
            });
        }
        if !e.common.is_in_paper_space {
            if let Some(b) = cad.bbox {
                let coords = [
                    b.min.x.value(),
                    b.min.y.value(),
                    b.max.x.value(),
                    b.max.y.value(),
                ];
                let extreme = coords.iter().any(|c| !c.is_finite() || c.abs() > 1e7);
                if extreme {
                    extreme_outliers += 1;
                    issues.push(QaPreflightIssue {
                        lane: "spatial_extents_outliers".into(),
                        severity: "error".into(),
                        code: "EXTREME_COORDINATE_OUTLIER".into(),
                        handle: cad.handle.clone(),
                        layer: Some(cad.layer.clone()),
                        message: format!(
                            "Entity '{}' has non-finite or extreme coordinate (> 1e7 m).",
                            handle_str
                        ),
                    });
                }
                let bbox = DxfBbox2 {
                    min_x: coords[0],
                    min_y: coords[1],
                    max_x: coords[2],
                    max_y: coords[3],
                };
                geom_records.push(PreflightEntGeom {
                    handle: handle_str,
                    entity_type: cad.entity_type,
                    layer: cad.layer,
                    bbox,
                    centroid: bbox.center(),
                });
            }
        }
    }

    // Viewports check (CEMP viewport XRecords).
    let viewports: Vec<DxfViewportRecord> = list_dxf_viewports(path_ref, None)?;
    let mut unlocked_viewport_count = 0usize;
    let mut empty_viewport_count = 0usize;
    for vp in &viewports {
        if !vp.locked {
            unlocked_viewport_count += 1;
            issues.push(QaPreflightIssue {
                lane: "paperspace_viewports".into(),
                severity: "warning".into(),
                code: "UNLOCKED_VIEWPORT".into(),
                handle: Some(vp.handle.clone()),
                layer: Some(vp.layer.clone()),
                message: format!(
                    "PaperSpace viewport '{}' on layout '{}' is not display-locked.",
                    vp.handle, vp.layout_name
                ),
            });
        }
        let has_model_entity = geom_records.iter().any(|r| {
            r.bbox.max_x >= vp.model_bbox_m[0] - 1e-6
                && r.bbox.min_x <= vp.model_bbox_m[2] + 1e-6
                && r.bbox.max_y >= vp.model_bbox_m[1] - 1e-6
                && r.bbox.min_y <= vp.model_bbox_m[3] + 1e-6
        });
        if !has_model_entity {
            empty_viewport_count += 1;
            issues.push(QaPreflightIssue {
                lane: "paperspace_viewports".into(),
                severity: "warning".into(),
                code: "EMPTY_VIEWPORT".into(),
                handle: Some(vp.handle.clone()),
                layer: Some(vp.layer.clone()),
                message: format!(
                    "PaperSpace viewport '{}' on layout '{}' covers no ModelSpace geometry.",
                    vp.handle, vp.layout_name
                ),
            });
        }
    }
    coverage.push(QaCoverageLane {
        lane: "paperspace_viewports".into(),
        status: if unlocked_viewport_count > 0 || empty_viewport_count > 0 {
            QaCoverageStatus::CheckedFailed
        } else {
            QaCoverageStatus::CheckedPassed
        },
        inspected_count: viewports.len(),
        issue_count: unlocked_viewport_count + empty_viewport_count,
        reason: None,
    });

    // Statistical spatial outlier check (IQR k=3.0 when >=5 geometric entities).
    let mut iqr_outliers = 0usize;
    if geom_records.len() >= 5 {
        let xs: Vec<f64> = geom_records.iter().map(|r| r.centroid[0]).collect();
        let ys: Vec<f64> = geom_records.iter().map(|r| r.centroid[1]).collect();
        let mx = preflight_sorted_median(&xs);
        let my = preflight_sorted_median(&ys);
        let mut dists: Vec<(usize, f64)> = geom_records
            .iter()
            .enumerate()
            .map(|(i, r)| (i, (r.centroid[0] - mx).hypot(r.centroid[1] - my)))
            .collect();
        dists.sort_by(|a, b| a.1.total_cmp(&b.1));
        let q1 = dists[dists.len() / 4].1;
        let q3 = dists[(dists.len() * 3) / 4].1;
        let iqr = q3 - q1;
        if iqr > 1e-6 {
            let threshold = q3 + 3.0 * iqr;
            for (idx, d) in dists {
                if d > threshold {
                    iqr_outliers += 1;
                    let r = &geom_records[idx];
                    issues.push(QaPreflightIssue {
                        lane: "spatial_extents_outliers".into(),
                        severity: "warning".into(),
                        code: "SPATIAL_STATISTICAL_OUTLIER".into(),
                        handle: if r.handle.is_empty() {
                            None
                        } else {
                            Some(r.handle.clone())
                        },
                        layer: Some(r.layer.clone()),
                        message: format!(
                            "{} '{}' centroid is {:.3} m from drawing core cluster (threshold {:.3} m).",
                            r.entity_type, r.handle, d, threshold
                        ),
                    });
                }
            }
        }
    }
    let spatial_outlier_count = extreme_outliers + iqr_outliers;
    coverage.push(QaCoverageLane {
        lane: "spatial_extents_outliers".into(),
        status: if geom_records.is_empty() {
            QaCoverageStatus::NotChecked
        } else if spatial_outlier_count > 0 {
            QaCoverageStatus::CheckedFailed
        } else {
            QaCoverageStatus::CheckedPassed
        },
        inspected_count: geom_records.len(),
        issue_count: spatial_outlier_count,
        reason: if geom_records.is_empty() {
            Some("No bounded ModelSpace entities present for extents check".into())
        } else if geom_records.len() < 5 {
            Some(
                "<5 entities: checked extreme coordinates; skipped statistical IQR outlier test"
                    .into(),
            )
        } else {
            None
        },
    });

    // 7. Titleblock attribute completeness lane (explicitly NotChecked if no tags/pattern requested).
    let mut missing_titleblock_tags = Vec::new();
    let mut tb_inspected = 0usize;
    let tb_lane = if required_titleblock_tags.is_empty() && titleblock_block_pattern.is_none() {
        QaCoverageLane {
            lane: "titleblock_attributes".into(),
            status: QaCoverageStatus::NotChecked,
            inspected_count: 0,
            issue_count: 0,
            reason: Some(
                "No required_titleblock_tags or titleblock_block_pattern configured by caller"
                    .into(),
            ),
        }
    } else {
        // Also inspect block definitions/inserts matched by pattern.
        let mut present_tags: BTreeSet<String> = BTreeSet::new();
        for rec in &insert_records {
            if let Some(pat) = titleblock_block_pattern {
                if !glob_match(pat, &rec.block_name) {
                    continue;
                }
            }
            tb_inspected += 1;
            for (tag, val) in &rec.attrs {
                if !val.trim().is_empty() {
                    present_tags.insert(tag.trim().to_ascii_uppercase());
                }
            }
        }
        for req_tag in required_titleblock_tags {
            let key = req_tag.trim().to_ascii_uppercase();
            if !present_tags.contains(&key) {
                missing_titleblock_tags.push(req_tag.clone());
                issues.push(QaPreflightIssue {
                    lane: "titleblock_attributes".into(),
                    severity: "error".into(),
                    code: "MISSING_TITLEBLOCK_TAG".into(),
                    handle: None,
                    layer: None,
                    message: format!(
                        "Required titleblock attribute '{}' is missing or empty.",
                        req_tag
                    ),
                });
            }
        }
        if tb_inspected == 0 && titleblock_block_pattern.is_some() {
            issues.push(QaPreflightIssue {
                lane: "titleblock_attributes".into(),
                severity: "error".into(),
                code: "TITLEBLOCK_INSERT_NOT_FOUND".into(),
                handle: None,
                layer: None,
                message: format!(
                    "No INSERT matched titleblock_block_pattern '{}'.",
                    titleblock_block_pattern.unwrap_or_default()
                ),
            });
        }
        let tb_issues = missing_titleblock_tags.len()
            + usize::from(tb_inspected == 0 && titleblock_block_pattern.is_some());
        QaCoverageLane {
            lane: "titleblock_attributes".into(),
            status: if tb_issues > 0 {
                QaCoverageStatus::CheckedFailed
            } else {
                QaCoverageStatus::CheckedPassed
            },
            inspected_count: tb_inspected,
            issue_count: tb_issues,
            reason: None,
        }
    };
    coverage.push(tb_lane);

    if limit > 0 && issues.len() > limit {
        issues.truncate(limit);
    }
    let is_ready = !issues.iter().any(|i| i.severity == "error");
    Ok(DxfPreflightReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        insunits_raw,
        total_modelspace_entities,
        total_paperspace_entities,
        block_definition_count: all_blocks.len(),
        unresolved_xref_count,
        cyclic_block_count,
        unsupported_blocking_count,
        proxy_or_raw_preserved_count,
        unlocked_viewport_count,
        empty_viewport_count,
        spatial_outlier_count,
        missing_titleblock_tags,
        qa_coverage: coverage,
        issues,
        is_ready,
        warnings,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DxfStandardsAuditOptions {
    #[serde(default)]
    pub layer_filters: Vec<String>,
    #[serde(default)]
    pub allowed_layer_regex: Option<String>,
    #[serde(default = "default_true_cadx6")]
    pub require_bylayer_color: bool,
    #[serde(default = "default_true_cadx6")]
    pub require_bylayer_linetype: bool,
    #[serde(default = "default_true_cadx6")]
    pub require_bylayer_lineweight: bool,
    #[serde(default)]
    pub allowed_text_styles: Vec<String>,
    #[serde(default)]
    pub allowed_dim_styles: Vec<String>,
    #[serde(default)]
    pub allowed_text_heights_m: Vec<f64>,
    #[serde(default = "default_true_cadx6")]
    pub flag_layer_zero_geometry: bool,
    #[serde(default = "default_true_cadx6")]
    pub flag_defpoints_geometry: bool,
    #[serde(default = "default_limit_cadx6")]
    pub limit: usize,
}

fn default_true_cadx6() -> bool {
    true
}

fn default_limit_cadx6() -> usize {
    200
}

impl Default for DxfStandardsAuditOptions {
    fn default() -> Self {
        Self {
            layer_filters: Vec::new(),
            allowed_layer_regex: None,
            require_bylayer_color: true,
            require_bylayer_linetype: true,
            require_bylayer_lineweight: true,
            allowed_text_styles: Vec::new(),
            allowed_dim_styles: Vec::new(),
            allowed_text_heights_m: Vec::new(),
            flag_layer_zero_geometry: true,
            flag_defpoints_geometry: true,
            limit: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DxfByLayerViolation {
    pub handle: String,
    pub entity_type: String,
    pub layer: String,
    pub rule: String,
    pub actual_value: String,
    pub expected_value: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfStandardsAuditReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub checked_layer_count: usize,
    pub checked_entity_count: usize,
    pub noncompliant_layer_names: Vec<String>,
    pub layer_zero_geometry_handles: Vec<String>,
    pub defpoints_violation_handles: Vec<String>,
    pub bylayer_color_violation_count: usize,
    pub bylayer_linetype_violation_count: usize,
    pub bylayer_lineweight_violation_count: usize,
    pub text_style_or_height_violation_count: usize,
    pub dim_style_violation_count: usize,
    pub violations: Vec<DxfByLayerViolation>,
    pub qa_coverage: Vec<QaCoverageLane>,
    pub is_clean: bool,
    pub warnings: Vec<String>,
}

fn layer_matches_any_glob(layer: &str, patterns: &[String]) -> bool {
    patterns.is_empty() || patterns.iter().any(|p| glob_match(p, layer))
}

fn matches_full_regex(text: &str, pattern: &str) -> Result<bool, DxfError> {
    let spans = find_text_pattern_spans(text, pattern, true, true, false)?;
    Ok(spans.iter().any(|&(s, e)| s == 0 && e == text.len()))
}

/// #80: Audits layer naming convention, layer `"0"`/`"DEFPOINTS"` discipline, `ByLayer` compliance
/// (`Color`, `Linetype`, and `LineWeight` `-1`/`0` vs `-2`/`-3`/explicit), text styles/heights, and dimstyles.
pub fn audit_dxf_standards_and_bylayer(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    options: &DxfStandardsAuditOptions,
) -> Result<DxfStandardsAuditReport, DxfError> {
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    // Validate regex upfront so invalid syntax fails fast explicitly.
    if let Some(ref re) = options.allowed_layer_regex {
        let _ = find_text_pattern_spans("0", re, true, true, false)?;
    }

    let layers = extract_layer_records(&doc.drawing, &doc.raw_scan);
    let mut noncompliant_layer_names = Vec::new();
    let mut checked_layer_count = 0usize;
    let mut violations = Vec::new();

    for l in &layers {
        if !layer_matches_any_glob(&l.name, &options.layer_filters) {
            continue;
        }
        checked_layer_count += 1;
        if let Some(ref re) = options.allowed_layer_regex {
            let exempt = l.name == "0" || l.name.eq_ignore_ascii_case("DEFPOINTS");
            if !exempt && !matches_full_regex(&l.name, re)? {
                noncompliant_layer_names.push(l.name.clone());
                violations.push(DxfByLayerViolation {
                    handle: String::new(),
                    entity_type: "LAYER".into(),
                    layer: l.name.clone(),
                    rule: "LAYER_NAMING_REGEX".into(),
                    actual_value: l.name.clone(),
                    expected_value: re.clone(),
                    message: format!("Layer '{}' violates naming regex '{}'.", l.name, re),
                });
            }
        }
    }

    let mut checked_entity_count = 0usize;
    let mut layer_zero_geometry_handles = Vec::new();
    let mut defpoints_violation_handles = Vec::new();
    let mut bylayer_color_violation_count = 0usize;
    let mut bylayer_linetype_violation_count = 0usize;
    let mut bylayer_lineweight_violation_count = 0usize;
    let mut text_style_or_height_violation_count = 0usize;
    let mut dim_style_violation_count = 0usize;

    for e in doc.drawing.entities() {
        if !layer_matches_any_glob(&e.common.layer, &options.layer_filters) {
            continue;
        }
        checked_entity_count += 1;
        let handle = if e.common.handle.0 != 0 {
            format!("{:X}", e.common.handle.0)
        } else {
            String::new()
        };
        let cad = convert_dxf_entity(e, scale, &tol)?;
        let etype = cad.entity_type.as_str();
        let layer = e.common.layer.as_str();

        // Layer 0 / DEFPOINTS rules
        if options.flag_layer_zero_geometry
            && layer == "0"
            && !matches!(cad.kind, DxfCadEntityKind::Insert { .. })
        {
            layer_zero_geometry_handles.push(handle.clone());
            violations.push(DxfByLayerViolation {
                handle: handle.clone(),
                entity_type: etype.into(),
                layer: layer.into(),
                rule: "LAYER_ZERO_NON_BLOCK_GEOMETRY".into(),
                actual_value: "0".into(),
                expected_value: "named discipline layer".into(),
                message: format!("{etype} '{handle}' placed directly on Layer '0'."),
            });
        }
        if options.flag_defpoints_geometry && layer.eq_ignore_ascii_case("DEFPOINTS") {
            defpoints_violation_handles.push(handle.clone());
            violations.push(DxfByLayerViolation {
                handle: handle.clone(),
                entity_type: etype.into(),
                layer: layer.into(),
                rule: "DEFPOINTS_DISCIPLINE_VIOLATION".into(),
                actual_value: layer.into(),
                expected_value: "non-DEFPOINTS layer".into(),
                message: format!("{etype} '{handle}' placed on non-plotting 'DEFPOINTS' layer."),
            });
        }

        // ByLayer Color / Linetype / LineWeight
        if options.require_bylayer_color && !e.common.color.is_by_layer() {
            bylayer_color_violation_count += 1;
            let actual = if e.common.color.is_by_block() {
                "ByBlock (0)".to_string()
            } else if e.common.color_24_bit != 0 {
                format!("RGB(0x{:06X})", e.common.color_24_bit)
            } else {
                format!("ACI({})", e.common.color.index().unwrap_or(255))
            };
            violations.push(DxfByLayerViolation {
                handle: handle.clone(),
                entity_type: etype.into(),
                layer: layer.into(),
                rule: "BYLAYER_COLOR".into(),
                actual_value: actual.clone(),
                expected_value: "ByLayer (256)".into(),
                message: format!(
                    "{etype} '{handle}' has explicit color {actual} instead of ByLayer."
                ),
            });
        }

        if options.require_bylayer_linetype {
            let lt = e.common.line_type_name.trim();
            let lt_ok = lt.is_empty() || lt.eq_ignore_ascii_case("BYLAYER");
            if !lt_ok {
                bylayer_linetype_violation_count += 1;
                violations.push(DxfByLayerViolation {
                    handle: handle.clone(),
                    entity_type: etype.into(),
                    layer: layer.into(),
                    rule: "BYLAYER_LINETYPE".into(),
                    actual_value: lt.into(),
                    expected_value: "ByLayer".into(),
                    message: format!("{etype} '{handle}' uses explicit linetype '{lt}'."),
                });
            }
        }

        if options.require_bylayer_lineweight {
            // In DXF: -1 = ByLayer, 0 = omitted group 370 (inherits ByLayer), -2 = ByBlock, -3 = ByLineWeightDefault, >0 = explicit mm*100.
            let lw = e.common.lineweight_enum_value;
            let lw_ok = lw == -1 || lw == 0;
            if !lw_ok {
                bylayer_lineweight_violation_count += 1;
                let desc = match lw {
                    -2 => "ByBlock (-2)".to_string(),
                    -3 => "ByLineWeightDefault (-3)".to_string(),
                    v => format!("{:.2} mm (enum={v})", f64::from(v) / 100.0),
                };
                violations.push(DxfByLayerViolation {
                    handle: handle.clone(),
                    entity_type: etype.into(),
                    layer: layer.into(),
                    rule: "BYLAYER_LINEWEIGHT".into(),
                    actual_value: desc.clone(),
                    expected_value: "ByLayer (-1)".into(),
                    message: format!(
                        "{etype} '{handle}' uses explicit lineweight {desc} instead of ByLayer."
                    ),
                });
            }
        }

        // Text styles & heights + DimStyles
        match &cad.kind {
            DxfCadEntityKind::Text {
                style, height_m, ..
            }
            | DxfCadEntityKind::MText {
                style, height_m, ..
            } => {
                if !options.allowed_text_styles.is_empty()
                    && !options
                        .allowed_text_styles
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case(style))
                {
                    text_style_or_height_violation_count += 1;
                    violations.push(DxfByLayerViolation {
                        handle: handle.clone(),
                        entity_type: etype.into(),
                        layer: layer.into(),
                        rule: "TEXT_STYLE_WHITELIST".into(),
                        actual_value: style.clone(),
                        expected_value: options.allowed_text_styles.join(", "),
                        message: format!(
                            "{etype} '{handle}' uses non-standard text style '{style}'."
                        ),
                    });
                }
                if !height_m.is_finite() || *height_m <= 0.0 {
                    text_style_or_height_violation_count += 1;
                    violations.push(DxfByLayerViolation {
                        handle: handle.clone(),
                        entity_type: etype.into(),
                        layer: layer.into(),
                        rule: "TEXT_HEIGHT_NON_POSITIVE".into(),
                        actual_value: format!("{height_m:.6}"),
                        expected_value: "> 0".into(),
                        message: format!("{etype} '{handle}' has invalid height {height_m} m."),
                    });
                } else if !options.allowed_text_heights_m.is_empty()
                    && !options
                        .allowed_text_heights_m
                        .iter()
                        .any(|h| (h - *height_m).abs() <= 1e-4)
                {
                    text_style_or_height_violation_count += 1;
                    violations.push(DxfByLayerViolation {
                        handle: handle.clone(),
                        entity_type: etype.into(),
                        layer: layer.into(),
                        rule: "TEXT_HEIGHT_WHITELIST".into(),
                        actual_value: format!("{height_m:.4} m"),
                        expected_value: options
                            .allowed_text_heights_m
                            .iter()
                            .map(|h| format!("{h:.4}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                        message: format!(
                            "{etype} '{handle}' height {height_m:.4} m not in allowed whitelist."
                        ),
                    });
                }
            }
            DxfCadEntityKind::Dimension {
                dimension_style, ..
            } if !options.allowed_dim_styles.is_empty()
                && !options
                    .allowed_dim_styles
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(dimension_style)) =>
            {
                dim_style_violation_count += 1;
                violations.push(DxfByLayerViolation {
                    handle: handle.clone(),
                    entity_type: etype.into(),
                    layer: layer.into(),
                    rule: "DIM_STYLE_WHITELIST".into(),
                    actual_value: dimension_style.clone(),
                    expected_value: options.allowed_dim_styles.join(", "),
                    message: format!(
                        "DIMENSION '{handle}' uses non-standard dimstyle '{dimension_style}'."
                    ),
                });
            }
            _ => {}
        }
    }

    let mut coverage = Vec::new();
    coverage.push(QaCoverageLane {
        lane: "layer_naming".into(),
        status: if options.allowed_layer_regex.is_none() {
            QaCoverageStatus::NotChecked
        } else if noncompliant_layer_names.is_empty() {
            QaCoverageStatus::CheckedPassed
        } else {
            QaCoverageStatus::CheckedFailed
        },
        inspected_count: checked_layer_count,
        issue_count: noncompliant_layer_names.len(),
        reason: if options.allowed_layer_regex.is_none() {
            Some("allowed_layer_regex not configured".into())
        } else {
            None
        },
    });
    coverage.push(QaCoverageLane {
        lane: "layer_zero_and_defpoints".into(),
        status: if !options.flag_layer_zero_geometry && !options.flag_defpoints_geometry {
            QaCoverageStatus::NotChecked
        } else if layer_zero_geometry_handles.is_empty() && defpoints_violation_handles.is_empty() {
            QaCoverageStatus::CheckedPassed
        } else {
            QaCoverageStatus::CheckedFailed
        },
        inspected_count: checked_entity_count,
        issue_count: layer_zero_geometry_handles.len() + defpoints_violation_handles.len(),
        reason: None,
    });
    coverage.push(QaCoverageLane {
        lane: "bylayer_color".into(),
        status: if !options.require_bylayer_color {
            QaCoverageStatus::NotChecked
        } else if bylayer_color_violation_count == 0 {
            QaCoverageStatus::CheckedPassed
        } else {
            QaCoverageStatus::CheckedFailed
        },
        inspected_count: checked_entity_count,
        issue_count: bylayer_color_violation_count,
        reason: None,
    });
    coverage.push(QaCoverageLane {
        lane: "bylayer_linetype".into(),
        status: if !options.require_bylayer_linetype {
            QaCoverageStatus::NotChecked
        } else if bylayer_linetype_violation_count == 0 {
            QaCoverageStatus::CheckedPassed
        } else {
            QaCoverageStatus::CheckedFailed
        },
        inspected_count: checked_entity_count,
        issue_count: bylayer_linetype_violation_count,
        reason: None,
    });
    coverage.push(QaCoverageLane {
        lane: "bylayer_lineweight".into(),
        status: if !options.require_bylayer_lineweight {
            QaCoverageStatus::NotChecked
        } else if bylayer_lineweight_violation_count == 0 {
            QaCoverageStatus::CheckedPassed
        } else {
            QaCoverageStatus::CheckedFailed
        },
        inspected_count: checked_entity_count,
        issue_count: bylayer_lineweight_violation_count,
        reason: None,
    });
    coverage.push(QaCoverageLane {
        lane: "text_styles_and_heights".into(),
        status: if text_style_or_height_violation_count == 0 {
            QaCoverageStatus::CheckedPassed
        } else {
            QaCoverageStatus::CheckedFailed
        },
        inspected_count: checked_entity_count,
        issue_count: text_style_or_height_violation_count,
        reason: None,
    });
    coverage.push(QaCoverageLane {
        lane: "dim_styles".into(),
        status: if options.allowed_dim_styles.is_empty() {
            QaCoverageStatus::NotChecked
        } else if dim_style_violation_count == 0 {
            QaCoverageStatus::CheckedPassed
        } else {
            QaCoverageStatus::CheckedFailed
        },
        inspected_count: checked_entity_count,
        issue_count: dim_style_violation_count,
        reason: if options.allowed_dim_styles.is_empty() {
            Some("allowed_dim_styles whitelist not configured".into())
        } else {
            None
        },
    });

    let is_clean = violations.is_empty();
    let cap = options.limit.max(1);
    if violations.len() > cap {
        violations.truncate(cap);
    }

    Ok(DxfStandardsAuditReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        checked_layer_count,
        checked_entity_count,
        noncompliant_layer_names,
        layer_zero_geometry_handles,
        defpoints_violation_handles,
        bylayer_color_violation_count,
        bylayer_linetype_violation_count,
        bylayer_lineweight_violation_count,
        text_style_or_height_violation_count,
        dim_style_violation_count,
        violations,
        qa_coverage: coverage,
        is_clean,
        warnings: Vec::new(),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfDimensionTruthFinding {
    pub handle: String,
    pub layer: String,
    pub dimension_style: String,
    pub subtype: DxfDimensionSubtype,
    pub measurement_unit: String,
    pub actual_measurement: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed_measurement: Option<f64>,
    pub effective_dimlfac: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parsed_override_number: Option<f64>,
    pub issues: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfDimensionTruthAuditReport {
    pub drawing_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub expected_dimlfac: f64,
    pub total_dimensions_checked: usize,
    pub stale_block_count: usize,
    pub dimlfac_tampered_count: usize,
    pub overridden_text_count: usize,
    pub numeric_disagreement_count: usize,
    pub findings: Vec<DxfDimensionTruthFinding>,
    pub is_clean: bool,
    pub warnings: Vec<String>,
}

fn scan_raw_dimlfac_metadata(
    bytes: &[u8],
) -> (Option<f64>, BTreeMap<String, f64>, BTreeMap<String, f64>) {
    let mut header_dimlfac = None;
    let mut style_dimlfac = BTreeMap::new();
    let mut entity_dimlfac = BTreeMap::new();
    let Ok(text) = std::str::from_utf8(bytes) else {
        return (header_dimlfac, style_dimlfac, entity_dimlfac);
    };
    let mut lines = text.lines();
    let mut section = String::new();
    let mut cur_header_var = String::new();
    let mut in_dimstyle = false;
    let mut cur_style_name = String::new();
    let mut cur_ent_handle = String::new();
    let mut cur_ent_type = String::new();
    let mut awaiting_144_val = false;
    let mut in_acad_xdata = false;
    let mut expecting_section = false;
    let mut expecting_table = false;

    while let (Some(c_line), Some(v_line)) = (lines.next(), lines.next()) {
        let Ok(code) = c_line.trim().parse::<i32>() else {
            continue;
        };
        let val = v_line.trim();
        if code == 0 {
            in_acad_xdata = false;
            awaiting_144_val = false;
            cur_ent_type = val.to_ascii_uppercase();
            cur_ent_handle.clear();
            cur_style_name.clear();
            expecting_section = val.eq_ignore_ascii_case("SECTION");
            if val.eq_ignore_ascii_case("ENDSEC") {
                section.clear();
                in_dimstyle = false;
            } else if val.eq_ignore_ascii_case("TABLE") {
                expecting_table = true;
            } else if val.eq_ignore_ascii_case("ENDTAB") {
                in_dimstyle = false;
            }
            continue;
        }
        if code == 2 && expecting_section {
            section = val.to_ascii_uppercase();
            expecting_section = false;
            continue;
        }
        if code == 2 && expecting_table {
            in_dimstyle = val.eq_ignore_ascii_case("DIMSTYLE");
            expecting_table = false;
            continue;
        }
        match section.as_str() {
            "HEADER" => {
                if code == 9 {
                    cur_header_var = val.to_string();
                } else if code == 40 && cur_header_var.eq_ignore_ascii_case("$DIMLFAC") {
                    if let Ok(v) = val.parse::<f64>() {
                        if v.is_finite() {
                            header_dimlfac = Some(v);
                        }
                    }
                }
            }
            "TABLES" if in_dimstyle && cur_ent_type == "DIMSTYLE" => {
                if code == 2 {
                    cur_style_name = val.to_ascii_uppercase();
                } else if code == 144 && !cur_style_name.is_empty() {
                    if let Ok(v) = val.parse::<f64>() {
                        if v.is_finite() {
                            style_dimlfac.insert(cur_style_name.clone(), v);
                        }
                    }
                }
            }
            "ENTITIES" if cur_ent_type == "DIMENSION" => {
                if code == 5 {
                    let norm = val.trim_start_matches('0');
                    cur_ent_handle = if norm.is_empty() {
                        "0".into()
                    } else {
                        norm.to_ascii_uppercase()
                    };
                } else if code == 1001 {
                    in_acad_xdata = val.eq_ignore_ascii_case("ACAD");
                    awaiting_144_val = false;
                } else if in_acad_xdata && code == 1070 {
                    awaiting_144_val = val.parse::<i32>().ok() == Some(144);
                } else if in_acad_xdata && awaiting_144_val && code == 1040 {
                    awaiting_144_val = false;
                    if let Ok(v) = val.parse::<f64>() {
                        if v.is_finite() && !cur_ent_handle.is_empty() {
                            entity_dimlfac.insert(cur_ent_handle.clone(), v);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (header_dimlfac, style_dimlfac, entity_dimlfac)
}

fn extract_dimension_override_number(raw: &str) -> Option<f64> {
    let clean = normalize_decimal_commas(&strip_mtext_formatting(raw));
    let bytes = clean.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some((v, _)) = read_leading_number(&clean[i..]) {
                return Some(v);
            }
        }
    }
    None
}

/// #81: Verifies every dimension's analytical definition-point measurement against cached `actual_measurement`,
/// checks `DIMLFAC` tampering, detects manual text overrides (`<>` absence/modification), and flags numeric disagreements.
pub fn audit_dxf_dimension_measurement_truth(
    path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
    expected_dimlfac: f64,
    measurement_tolerance_m: f64,
    flag_any_text_override: bool,
    limit: usize,
) -> Result<DxfDimensionTruthAuditReport, DxfError> {
    if !expected_dimlfac.is_finite() || expected_dimlfac <= 0.0 {
        return Err(DxfError::InvalidQuery(
            "expected_dimlfac must be finite and > 0".into(),
        ));
    }
    if !measurement_tolerance_m.is_finite() || measurement_tolerance_m <= 0.0 {
        return Err(DxfError::InvalidQuery(
            "measurement_tolerance_m must be finite and > 0".into(),
        ));
    }
    let doc = load_dxf_document(path)?;
    let (source_units, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();

    let (header_dimlfac, raw_style_dimlfac, raw_entity_dimlfac) =
        scan_raw_dimlfac_metadata(&doc.bytes);
    let mut dimstyle_lfac_map: BTreeMap<String, f64> = BTreeMap::new();
    for ds in doc.drawing.dim_styles() {
        let lfac = if (ds.dimension_linear_measurement_scale_factor - 1.0).abs() > 1e-9
            || !raw_style_dimlfac.contains_key(&ds.name.to_ascii_uppercase())
        {
            ds.dimension_linear_measurement_scale_factor
        } else {
            raw_style_dimlfac[&ds.name.to_ascii_uppercase()]
        };
        dimstyle_lfac_map.insert(ds.name.to_ascii_uppercase(), lfac);
    }
    for (k, v) in raw_style_dimlfac {
        dimstyle_lfac_map.entry(k).or_insert(v);
    }

    let mut total_dimensions_checked = 0usize;
    let mut stale_block_count = 0usize;
    let mut dimlfac_tampered_count = 0usize;
    let mut overridden_text_count = 0usize;
    let mut numeric_disagreement_count = 0usize;
    let mut findings = Vec::new();

    for e in doc.drawing.entities() {
        let cad = convert_dxf_entity(e, scale, &tol)?;
        let DxfCadEntityKind::Dimension {
            subtype,
            actual_measurement,
            measurement_unit,
            computed_measurement,
            override_text,
            is_text_overridden,
            dimension_style,
            ..
        } = &cad.kind
        else {
            continue;
        };
        total_dimensions_checked += 1;
        let handle = cad.handle.clone().unwrap_or_default();
        let mut issue_tags = Vec::new();
        let mut details = Vec::new();

        // 1. DIMLFAC check
        let style_key = dimension_style.trim().to_ascii_uppercase();
        let effective_dimlfac = raw_entity_dimlfac
            .get(&handle)
            .copied()
            .or_else(|| dimstyle_lfac_map.get(&style_key).copied())
            .or(header_dimlfac)
            .unwrap_or(1.0);
        if !matches!(subtype, DxfDimensionSubtype::Angular3Point)
            && (effective_dimlfac - expected_dimlfac).abs() > 1e-6
        {
            dimlfac_tampered_count += 1;
            issue_tags.push("dimlfac_tampered".to_string());
            details.push(format!(
                "effective DIMLFAC={effective_dimlfac:.4} != expected {expected_dimlfac:.4}"
            ));
        }

        // 2. Stale dimension block check
        let cmp_tol = if matches!(subtype, DxfDimensionSubtype::Angular3Point) {
            1e-4
        } else {
            measurement_tolerance_m
        };
        if let Some(comp) = computed_measurement {
            if (comp - *actual_measurement).abs() > cmp_tol {
                stale_block_count += 1;
                issue_tags.push("stale_dimension_block".to_string());
                details.push(format!(
                    "computed={comp:.4} {measurement_unit} != actual={actual_measurement:.4} {measurement_unit}"
                ));
            }
        }

        // 3. Text override & 4. Numeric disagreement
        let mut parsed_num = None;
        let raw_ov = override_text.as_deref().unwrap_or("");
        let trimmed_ov = raw_ov.trim();
        let has_manual_override =
            *is_text_overridden && !trimmed_ov.is_empty() && trimmed_ov != "<>"
                || (!raw_ov.is_empty() && trimmed_ov.is_empty());
        if has_manual_override {
            overridden_text_count += 1;
            if flag_any_text_override {
                issue_tags.push("manual_text_override".to_string());
                details.push(format!("manual text override='{raw_ov}'"));
            }
            if !trimmed_ov.contains("<>") {
                if let Some(num) = extract_dimension_override_number(raw_ov) {
                    parsed_num = Some(num);
                    let ref_val = computed_measurement.unwrap_or(*actual_measurement);
                    let disagrees = if matches!(subtype, DxfDimensionSubtype::Angular3Point) {
                        let ref_deg = ref_val.to_degrees();
                        (num - ref_deg).abs() > 0.05 && (num - ref_val).abs() > cmp_tol
                    } else {
                        let ref_drawing_units = if scale > 0.0 {
                            ref_val / scale
                        } else {
                            ref_val
                        };
                        (num - ref_val).abs() > measurement_tolerance_m
                            && (num - ref_drawing_units).abs()
                                > (measurement_tolerance_m / scale.max(1e-9)).max(1e-4)
                    };
                    if disagrees {
                        numeric_disagreement_count += 1;
                        issue_tags.push("numeric_disagreement".to_string());
                        details.push(format!(
                            "override numeric {num} disagrees with true geometry {ref_val:.4} {measurement_unit}"
                        ));
                    }
                }
            }
        }

        if !issue_tags.is_empty() {
            findings.push(DxfDimensionTruthFinding {
                handle: handle.clone(),
                layer: cad.layer.clone(),
                dimension_style: dimension_style.clone(),
                subtype: *subtype,
                measurement_unit: measurement_unit.clone(),
                actual_measurement: *actual_measurement,
                computed_measurement: *computed_measurement,
                effective_dimlfac,
                override_text: override_text.clone(),
                parsed_override_number: parsed_num,
                issues: issue_tags,
                message: format!("DIMENSION '{handle}': {}", details.join("; ")),
            });
        }
    }

    let is_clean = stale_block_count == 0
        && dimlfac_tampered_count == 0
        && numeric_disagreement_count == 0
        && (!flag_any_text_override || overridden_text_count == 0);

    let cap = limit.max(1);
    if findings.len() > cap {
        findings.truncate(cap);
    }

    Ok(DxfDimensionTruthAuditReport {
        drawing_fingerprint: doc.fingerprint,
        source_units,
        expected_dimlfac,
        total_dimensions_checked,
        stale_block_count,
        dimlfac_tampered_count,
        overridden_text_count,
        numeric_disagreement_count,
        findings,
        is_clean,
        warnings: Vec::new(),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfTextDiffEntry {
    pub handle: String,
    pub entity_type: String,
    pub before_text: String,
    pub after_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfDimensionDelta {
    pub handle: String,
    pub measurement_unit: String,
    pub before_measurement: f64,
    pub after_measurement: f64,
    pub delta: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfEntityRevisionDiff {
    pub status: String,
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_target_handle: Option<String>,
    pub entity_type: String,
    pub before_layer: Option<String>,
    pub after_layer: Option<String>,
    pub changed_fields: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_bbox_m: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_bbox_m: Option<[f64; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfRevisionDiffReport {
    pub baseline_sha256: String,
    pub target_sha256: String,
    pub identical: bool,
    pub baseline_entity_count: usize,
    pub target_entity_count: usize,
    pub added_count: usize,
    pub removed_count: usize,
    pub geometry_modified_count: usize,
    pub property_modified_count: usize,
    pub unchanged_count: usize,
    pub text_changes: Vec<DxfTextDiffEntry>,
    pub dimension_measurement_deltas: Vec<DxfDimensionDelta>,
    pub changed_bounding_boxes_m: Vec<[f64; 4]>,
    pub entity_diffs: Vec<DxfEntityRevisionDiff>,
    pub warnings: Vec<String>,
}

struct DiffSnapshot {
    handle: String,
    entity_type: String,
    layer: String,
    color_sig: String,
    linetype: String,
    lineweight: i16,
    text: Option<String>,
    dim_measurement: Option<(String, f64)>,
    geom_tokens: Vec<f64>,
    bbox: Option<[f64; 4]>,
}

fn push_pt(out: &mut Vec<f64>, p: &cemp_geometry::Point3) {
    out.push(p.x.value());
    out.push(p.y.value());
    out.push(p.z.value());
}

fn build_diff_snapshots(
    path: &Path,
    unit_override: Option<DxfDrawingUnits>,
) -> Result<(String, Vec<DiffSnapshot>), DxfError> {
    let doc = load_dxf_document(path)?;
    let (_, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let tol = cemp_geometry::GeometricTolerance::default();
    let mut out = Vec::new();
    for (idx, e) in doc.drawing.entities().enumerate() {
        let cad = convert_dxf_entity(e, scale, &tol)?;
        let handle = cad
            .handle
            .clone()
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| format!("IDX_{idx}"));
        let color_sig = if e.common.color.is_by_layer() {
            "ByLayer".to_string()
        } else if e.common.color.is_by_block() {
            "ByBlock".to_string()
        } else if e.common.color_24_bit != 0 {
            format!("RGB:{:06X}", e.common.color_24_bit)
        } else {
            format!("ACI:{}", e.common.color.index().unwrap_or(255))
        };
        let linetype = if e.common.line_type_name.trim().is_empty() {
            "ByLayer".to_string()
        } else {
            e.common.line_type_name.to_ascii_uppercase()
        };
        let mut geom_tokens = Vec::new();
        let mut text = None;
        let mut dim_measurement = None;
        match &cad.kind {
            DxfCadEntityKind::Line { start, end, .. } => {
                push_pt(&mut geom_tokens, start);
                push_pt(&mut geom_tokens, end);
            }
            DxfCadEntityKind::Circle {
                center, radius_m, ..
            } => {
                push_pt(&mut geom_tokens, center);
                geom_tokens.push(*radius_m);
            }
            DxfCadEntityKind::Arc {
                center,
                radius_m,
                start_angle_rad,
                end_angle_rad,
                ..
            } => {
                push_pt(&mut geom_tokens, center);
                geom_tokens.push(*radius_m);
                geom_tokens.push(*start_angle_rad);
                geom_tokens.push(*end_angle_rad);
            }
            DxfCadEntityKind::LwPolyline {
                vertices,
                is_closed,
                elevation_m,
                ..
            } => {
                geom_tokens.push(if *is_closed { 1.0 } else { 0.0 });
                geom_tokens.push(*elevation_m);
                for v in vertices {
                    geom_tokens.push(v.x_m);
                    geom_tokens.push(v.y_m);
                    geom_tokens.push(v.bulge);
                }
            }
            DxfCadEntityKind::Polyline {
                vertices,
                is_closed,
                ..
            } => {
                geom_tokens.push(if *is_closed { 1.0 } else { 0.0 });
                for v in vertices {
                    geom_tokens.push(v.x_m);
                    geom_tokens.push(v.y_m);
                    geom_tokens.push(v.z_m);
                    geom_tokens.push(v.bulge);
                }
            }
            DxfCadEntityKind::Text {
                value,
                location,
                height_m,
                rotation_deg,
                ..
            } => {
                push_pt(&mut geom_tokens, location);
                geom_tokens.push(*height_m);
                geom_tokens.push(*rotation_deg);
                text = Some(value.clone());
            }
            DxfCadEntityKind::MText {
                plain_text,
                insertion_point,
                height_m,
                rotation_rad,
                ..
            } => {
                push_pt(&mut geom_tokens, insertion_point);
                geom_tokens.push(*height_m);
                geom_tokens.push(*rotation_rad);
                text = Some(plain_text.clone());
            }
            DxfCadEntityKind::Insert {
                insertion_point,
                scale: isc,
                rotation_deg,
                attributes,
                ..
            } => {
                push_pt(&mut geom_tokens, insertion_point);
                geom_tokens.extend_from_slice(isc);
                geom_tokens.push(*rotation_deg);
                if !attributes.is_empty() {
                    text = Some(
                        attributes
                            .iter()
                            .map(|a| format!("{}={}", a.tag, a.value))
                            .collect::<Vec<_>>()
                            .join(";"),
                    );
                }
            }
            DxfCadEntityKind::Dimension {
                actual_measurement,
                measurement_unit,
                override_text,
                definition_point_1,
                definition_points,
                text_mid_point,
                ..
            } => {
                push_pt(&mut geom_tokens, definition_point_1);
                push_pt(&mut geom_tokens, text_mid_point);
                for dp in definition_points {
                    push_pt(&mut geom_tokens, dp);
                }
                text = override_text.clone();
                dim_measurement = Some((measurement_unit.clone(), *actual_measurement));
            }
            DxfCadEntityKind::PointEntity { location, .. } => {
                push_pt(&mut geom_tokens, location);
            }
            _ => {
                if let Some(ref b) = cad.bbox {
                    geom_tokens.extend_from_slice(&[
                        b.min.x.value(),
                        b.min.y.value(),
                        b.max.x.value(),
                        b.max.y.value(),
                    ]);
                }
            }
        }
        let bbox = cad.bbox.map(|b| {
            [
                b.min.x.value(),
                b.min.y.value(),
                b.max.x.value(),
                b.max.y.value(),
            ]
        });
        out.push(DiffSnapshot {
            handle,
            entity_type: cad.entity_type,
            layer: cad.layer,
            color_sig,
            linetype,
            lineweight: e.common.lineweight_enum_value,
            text,
            dim_measurement,
            geom_tokens,
            bbox,
        });
    }
    Ok((doc.fingerprint, out))
}

fn same_geom_within_tol(a: &[f64], b: &[f64], tol: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= tol)
}

/// #83: Compares two DXF drawing revisions by SHA-256 digest, entity handle matching, and spatial signature matching.
pub fn diff_dxf_drawings(
    baseline_path: impl AsRef<Path>,
    baseline_unit_override: Option<DxfDrawingUnits>,
    target_path: impl AsRef<Path>,
    target_unit_override: Option<DxfDrawingUnits>,
    linear_tolerance_m: f64,
    include_unchanged: bool,
    limit: usize,
) -> Result<DxfRevisionDiffReport, DxfError> {
    if !linear_tolerance_m.is_finite() || linear_tolerance_m <= 0.0 {
        return Err(DxfError::InvalidQuery(
            "linear_tolerance_m must be finite and > 0".into(),
        ));
    }
    let (baseline_sha, base_snaps) =
        build_diff_snapshots(baseline_path.as_ref(), baseline_unit_override)?;
    let (target_sha, targ_snaps) =
        build_diff_snapshots(target_path.as_ref(), target_unit_override)?;

    if baseline_sha == target_sha {
        return Ok(DxfRevisionDiffReport {
            baseline_sha256: baseline_sha,
            target_sha256: target_sha,
            identical: true,
            baseline_entity_count: base_snaps.len(),
            target_entity_count: targ_snaps.len(),
            added_count: 0,
            removed_count: 0,
            geometry_modified_count: 0,
            property_modified_count: 0,
            unchanged_count: base_snaps.len(),
            text_changes: Vec::new(),
            dimension_measurement_deltas: Vec::new(),
            changed_bounding_boxes_m: Vec::new(),
            entity_diffs: Vec::new(),
            warnings: Vec::new(),
        });
    }

    let mut target_by_handle: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, s) in targ_snaps.iter().enumerate() {
        target_by_handle.insert(s.handle.clone(), idx);
    }

    let mut base_matched = vec![false; base_snaps.len()];
    let mut targ_matched = vec![false; targ_snaps.len()];
    let mut matched_pairs: Vec<(usize, usize)> = Vec::new();

    // Pass 1: handle reconciliation
    for (bi, b) in base_snaps.iter().enumerate() {
        if let Some(&ti) = target_by_handle.get(&b.handle) {
            if b.entity_type == targ_snaps[ti].entity_type {
                base_matched[bi] = true;
                targ_matched[ti] = true;
                matched_pairs.push((bi, ti));
            }
        }
    }

    // Pass 2: spatial signature fallback for renumbered handles
    for (bi, b) in base_snaps.iter().enumerate() {
        if base_matched[bi] {
            continue;
        }
        if let Some((ti, _)) = targ_snaps.iter().enumerate().find(|(ti, t)| {
            !targ_matched[*ti]
                && t.entity_type == b.entity_type
                && same_geom_within_tol(&b.geom_tokens, &t.geom_tokens, linear_tolerance_m)
        }) {
            base_matched[bi] = true;
            targ_matched[ti] = true;
            matched_pairs.push((bi, ti));
        }
    }

    let mut geometry_modified_count = 0usize;
    let mut property_modified_count = 0usize;
    let mut unchanged_count = 0usize;
    let mut text_changes = Vec::new();
    let mut dimension_measurement_deltas = Vec::new();
    let mut changed_bounding_boxes_m = Vec::new();
    let mut entity_diffs = Vec::new();

    for (bi, ti) in matched_pairs {
        let b = &base_snaps[bi];
        let t = &targ_snaps[ti];
        let geom_changed =
            !same_geom_within_tol(&b.geom_tokens, &t.geom_tokens, linear_tolerance_m);
        let mut prop_fields = Vec::new();
        if b.layer != t.layer {
            prop_fields.push("layer".into());
        }
        if b.color_sig != t.color_sig {
            prop_fields.push("color".into());
        }
        if b.linetype != t.linetype {
            prop_fields.push("linetype".into());
        }
        if b.lineweight != t.lineweight {
            prop_fields.push("lineweight".into());
        }
        if b.text != t.text {
            prop_fields.push("text".into());
            text_changes.push(DxfTextDiffEntry {
                handle: t.handle.clone(),
                entity_type: t.entity_type.clone(),
                before_text: b.text.clone().unwrap_or_default(),
                after_text: t.text.clone().unwrap_or_default(),
            });
        }
        if let (Some((unit, bm)), Some((_, tm))) = (&b.dim_measurement, &t.dim_measurement) {
            if (tm - bm).abs() > linear_tolerance_m {
                prop_fields.push("dimension_measurement".into());
                dimension_measurement_deltas.push(DxfDimensionDelta {
                    handle: t.handle.clone(),
                    measurement_unit: unit.clone(),
                    before_measurement: *bm,
                    after_measurement: *tm,
                    delta: tm - bm,
                });
            }
        }
        let status = if geom_changed {
            geometry_modified_count += 1;
            if let Some(bb) = b.bbox {
                changed_bounding_boxes_m.push(bb);
            }
            if let Some(tb) = t.bbox {
                changed_bounding_boxes_m.push(tb);
            }
            prop_fields.insert(0, "geometry".into());
            "geometry_modified"
        } else if !prop_fields.is_empty() {
            property_modified_count += 1;
            if let Some(tb) = t.bbox {
                changed_bounding_boxes_m.push(tb);
            }
            "property_modified"
        } else {
            unchanged_count += 1;
            "unchanged"
        };

        if status != "unchanged" || include_unchanged {
            entity_diffs.push(DxfEntityRevisionDiff {
                status: status.into(),
                handle: b.handle.clone(),
                matched_target_handle: (b.handle != t.handle).then(|| t.handle.clone()),
                entity_type: t.entity_type.clone(),
                before_layer: Some(b.layer.clone()),
                after_layer: Some(t.layer.clone()),
                changed_fields: prop_fields,
                before_bbox_m: b.bbox,
                after_bbox_m: t.bbox,
            });
        }
    }

    let mut removed_count = 0usize;
    for (bi, b) in base_snaps.iter().enumerate() {
        if !base_matched[bi] {
            removed_count += 1;
            if let Some(bb) = b.bbox {
                changed_bounding_boxes_m.push(bb);
            }
            entity_diffs.push(DxfEntityRevisionDiff {
                status: "removed".into(),
                handle: b.handle.clone(),
                matched_target_handle: None,
                entity_type: b.entity_type.clone(),
                before_layer: Some(b.layer.clone()),
                after_layer: None,
                changed_fields: vec!["entity".into()],
                before_bbox_m: b.bbox,
                after_bbox_m: None,
            });
        }
    }

    let mut added_count = 0usize;
    for (ti, t) in targ_snaps.iter().enumerate() {
        if !targ_matched[ti] {
            added_count += 1;
            if let Some(tb) = t.bbox {
                changed_bounding_boxes_m.push(tb);
            }
            entity_diffs.push(DxfEntityRevisionDiff {
                status: "added".into(),
                handle: t.handle.clone(),
                matched_target_handle: Some(t.handle.clone()),
                entity_type: t.entity_type.clone(),
                before_layer: None,
                after_layer: Some(t.layer.clone()),
                changed_fields: vec!["entity".into()],
                before_bbox_m: None,
                after_bbox_m: t.bbox,
            });
        }
    }

    let identical = added_count == 0
        && removed_count == 0
        && geometry_modified_count == 0
        && property_modified_count == 0;
    let cap = limit.max(1);
    if entity_diffs.len() > cap {
        entity_diffs.truncate(cap);
    }

    Ok(DxfRevisionDiffReport {
        baseline_sha256: baseline_sha,
        target_sha256: target_sha,
        identical,
        baseline_entity_count: base_snaps.len(),
        target_entity_count: targ_snaps.len(),
        added_count,
        removed_count,
        geometry_modified_count,
        property_modified_count,
        unchanged_count,
        text_changes,
        dimension_measurement_deltas,
        changed_bounding_boxes_m,
        entity_diffs,
        warnings: Vec::new(),
    })
}
