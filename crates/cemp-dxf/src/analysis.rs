//! 2D Intersection, OSNAP Extraction (`#76`) and Spatial Topology QA (`#82`) on DXF documents.

use crate::cad_model::{
    convert_dxf_entity, extract_block_definitions, extract_layer_records, resolve_drawing_units,
    DxfCadEntity, DxfCadEntityKind,
};
use crate::error::DxfError;
use crate::query::load_dxf_document;
use crate::units::DxfDrawingUnits;
use cemp_geometry::topology2d::{
    audit_topology_2d, compute_curve_intersections_2d, extract_osnap_points_2d, Curve2d,
    ExtendMode, IntersectionKind2d, OsnapKind, Pt2, TopologyAuditEntity, TopologyCollisionFinding,
    TopologyDuplicateFinding, TopologyNearGapFinding, TopologyOvershootFinding, Vertex2d,
};
use cemp_units::{
    EngineeringTable, TableCell, TableCellValue, TableColumn, TableDataType, TableDefinition,
    TableRow,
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
