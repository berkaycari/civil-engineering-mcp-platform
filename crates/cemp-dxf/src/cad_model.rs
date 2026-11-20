use crate::error::DxfError;
use crate::raw_scan::{DxfRawCodePair, RawDxfScan, RawHatchEntity};
use crate::units::DxfDrawingUnits;
use cemp_geometry::{BoundingBox3, GeometricTolerance, Point3, Vector3};
use dxf::entities::{Entity, EntityType};
use dxf::Drawing;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Rich DXF layer metadata including visual properties and frozen/locked state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfLayerRecord {
    pub name: String,
    pub color_index: Option<i16>,
    pub is_on: bool,
    pub is_frozen: bool,
    pub is_locked: bool,
    pub is_plotted: bool,
    pub linetype: String,
    pub lineweight: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DxfVertex2D {
    pub x_m: f64,
    pub y_m: f64,
    pub bulge: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfVertex3D {
    pub x_m: f64,
    pub y_m: f64,
    pub z_m: f64,
    pub bulge: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfAttributeInfo {
    pub tag: String,
    pub value: String,
    pub location: Point3,
    pub height_m: f64,
    pub rotation_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfAttributeDefinitionInfo {
    pub tag: String,
    pub prompt: String,
    pub default_value: String,
    pub location: Point3,
    pub height_m: f64,
    pub rotation_deg: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DxfDimensionSubtype {
    LinearOrAligned,
    Radial,
    Diameter,
    Angular3Point,
    Ordinate,
}

/// Complete typed CAD entity kinds extracted from DXF (2D + 3D + Annotations + Blocks + Complex curves).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DxfCadEntityKind {
    Line {
        start: Point3,
        end: Point3,
        thickness_m: f64,
        normal: [f64; 3],
    },
    Circle {
        center: Point3,
        radius_m: f64,
        thickness_m: f64,
        normal: [f64; 3],
    },
    Arc {
        center: Point3,
        radius_m: f64,
        start_angle_rad: f64,
        end_angle_rad: f64,
        thickness_m: f64,
        normal: [f64; 3],
    },
    LwPolyline {
        vertices: Vec<DxfVertex2D>,
        is_closed: bool,
        elevation_m: f64,
        normal: [f64; 3],
    },
    Polyline {
        vertices: Vec<DxfVertex3D>,
        is_closed: bool,
        is_3d: bool,
        polyline_type: String,
        elevation_m: f64,
        normal: [f64; 3],
    },
    Text {
        value: String,
        location: Point3,
        alignment_point: Option<Point3>,
        height_m: f64,
        rotation_deg: f64,
        style: String,
        horizontal_justification: String,
        vertical_justification: String,
        normal: [f64; 3],
    },
    MText {
        raw_text: String,
        plain_text: String,
        insertion_point: Point3,
        height_m: f64,
        reference_width_m: f64,
        rotation_rad: f64,
        attachment_point: String,
        style: String,
        normal: [f64; 3],
    },
    Insert {
        block_name: String,
        insertion_point: Point3,
        scale: [f64; 3],
        rotation_deg: f64,
        column_count: i16,
        row_count: i16,
        column_spacing_m: f64,
        row_spacing_m: f64,
        normal: [f64; 3],
        attributes: Vec<DxfAttributeInfo>,
    },
    Attribute {
        tag: String,
        value: String,
        location: Point3,
        height_m: f64,
        rotation_deg: f64,
    },
    Attdef {
        tag: String,
        prompt: String,
        default_value: String,
        location: Point3,
        height_m: f64,
        rotation_deg: f64,
    },
    Dimension {
        subtype: DxfDimensionSubtype,
        dimension_type_raw: String,
        actual_measurement: f64,
        measurement_unit: String,
        computed_measurement: Option<f64>,
        override_text: Option<String>,
        is_text_overridden: bool,
        definition_point_1: Point3,
        definition_points: Vec<Point3>,
        text_mid_point: Point3,
        dimension_style: String,
        block_name: String,
        rotation_deg: f64,
        normal: [f64; 3],
    },
    Hatch {
        pattern_name: String,
        solid_fill: bool,
        associative: bool,
        hatch_style: i32,
        angle_deg: f64,
        scale_or_spacing: f64,
        elevation_m: f64,
        boundary_loop_count: usize,
        seed_point_count: usize,
        normal: [f64; 3],
        raw_pairs: Vec<DxfRawCodePair>,
    },
    Spline {
        degree: i32,
        flags: i32,
        is_closed: bool,
        is_periodic: bool,
        is_rational: bool,
        control_points: Vec<Point3>,
        fit_points: Vec<Point3>,
        knot_values: Vec<f64>,
        weight_values: Vec<f64>,
        normal: [f64; 3],
    },
    Ellipse {
        center: Point3,
        major_axis_m: [f64; 3],
        minor_axis_ratio: f64,
        start_parameter: f64,
        end_parameter: f64,
        is_full_ellipse: bool,
        normal: [f64; 3],
    },
    Face3d {
        corners: [Point3; 4],
        edge_flags: i32,
    },
    PointEntity {
        location: Point3,
        thickness_m: f64,
    },
    Ray {
        base_point: Point3,
        direction_vector: [f64; 3],
    },
    XLine {
        base_point: Point3,
        direction_vector: [f64; 3],
    },
    Solid2d {
        corners: Vec<Point3>,
        thickness_m: f64,
        normal: [f64; 3],
    },
    Unsupported {
        entity_type: String,
        reason: String,
        raw_pairs: Vec<DxfRawCodePair>,
    },
}

/// Canonical unit-normalized DXF CAD entity for inspection and query results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfCadEntity {
    pub handle: Option<String>,
    pub entity_type: String,
    pub layer: String,
    pub color_index: Option<i16>,
    pub coordinate_system: String,
    pub bbox: Option<BoundingBox3>,
    pub kind: DxfCadEntityKind,
}

/// Summary and entities of a DXF `BLOCK` table definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfBlockDefinition {
    pub name: String,
    pub layer: String,
    pub base_point: Point3,
    pub is_anonymous: bool,
    pub is_xref: bool,
    pub xref_path: Option<String>,
    pub description: Option<String>,
    pub is_in_paperspace: bool,
    pub entity_count: usize,
    pub counts_by_type: BTreeMap<String, usize>,
    pub attribute_definitions: Vec<DxfAttributeDefinitionInfo>,
    pub nested_block_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<DxfCadEntity>,
}

/// Expanded hierarchical insert summary with explicit recursion-cycle detection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfExpandedInsertNode {
    pub block_name: String,
    pub handle: Option<String>,
    pub layer: String,
    pub depth: usize,
    pub insertion_point: Point3,
    pub nested_children: Vec<DxfExpandedInsertNode>,
}

/// Resolves effective drawing units from `$INSUNITS` + optional caller override.
pub fn resolve_drawing_units(
    drawing: &Drawing,
    unit_override: Option<DxfDrawingUnits>,
) -> Result<(DxfDrawingUnits, f64), DxfError> {
    let header_units = DxfDrawingUnits::from_dxf_units(drawing.header.default_drawing_units)?;
    let effective_units = match (header_units, unit_override) {
        (DxfDrawingUnits::Unitless, None) => {
            return Err(DxfError::UnitlessDrawingWithoutOverride);
        }
        (DxfDrawingUnits::Unitless, Some(DxfDrawingUnits::Unitless)) => {
            return Err(DxfError::UnitlessDrawingWithoutOverride);
        }
        (DxfDrawingUnits::Unitless, Some(override_unit)) => override_unit,
        (_, Some(DxfDrawingUnits::Unitless)) => {
            return Err(DxfError::UnitlessDrawingWithoutOverride);
        }
        (_, Some(override_unit)) => override_unit,
        (units, None) => units,
    };
    let scale = effective_units.to_meters_factor()?;
    Ok((effective_units, scale))
}

/// Extracts complete layer visual properties merging `dxf::Drawing` and raw DXF table flags (`70`).
pub fn extract_layer_records(drawing: &Drawing, scan: &RawDxfScan) -> Vec<DxfLayerRecord> {
    let mut records = Vec::new();
    let mut seen = BTreeSet::new();
    for layer in drawing.layers() {
        let name = if layer.name.trim().is_empty() {
            "0".to_string()
        } else {
            layer.name.clone()
        };
        let raw_meta = scan.layer_flags.get(&name);
        let color_index = layer.color.index().map(|i| i as i16);
        let is_on = raw_meta.map(|m| m.is_on).unwrap_or(layer.is_layer_on);
        let is_frozen = raw_meta.map(|m| m.is_frozen).unwrap_or(false);
        let is_locked = raw_meta.map(|m| m.is_locked).unwrap_or(false);
        let linetype = if layer.line_type_name.trim().is_empty() {
            raw_meta
                .and_then(|m| m.linetype.clone())
                .unwrap_or_else(|| "CONTINUOUS".to_string())
        } else {
            layer.line_type_name.clone()
        };
        seen.insert(name.clone());
        records.push(DxfLayerRecord {
            name,
            color_index,
            is_on,
            is_frozen,
            is_locked,
            is_plotted: layer.is_layer_plotted,
            linetype,
            lineweight: raw_meta
                .and_then(|m| m.lineweight_raw)
                .map(|lw| lw.to_string())
                .unwrap_or_else(|| format!("{:?}", layer.line_weight)),
        });
    }
    for (name, meta) in &scan.layer_flags {
        if seen.insert(name.clone()) {
            records.push(DxfLayerRecord {
                name: name.clone(),
                color_index: meta.color_raw.map(|c| c.abs()),
                is_on: meta.is_on,
                is_frozen: meta.is_frozen,
                is_locked: meta.is_locked,
                is_plotted: true,
                linetype: meta
                    .linetype
                    .clone()
                    .unwrap_or_else(|| "CONTINUOUS".to_string()),
                lineweight: "Default".to_string(),
            });
        }
    }
    records.sort_by(|a, b| a.name.cmp(&b.name));
    records
}

fn scaled_point(p: &dxf::Point, scale: f64) -> Result<Point3, DxfError> {
    Point3::from_xyz_meters(p.x * scale, p.y * scale, p.z * scale).map_err(DxfError::from)
}

fn validate_normal(v: &dxf::Vector) -> Result<[f64; 3], DxfError> {
    let vec3 = Vector3::new(v.x, v.y, v.z)?;
    Ok([vec3.x, vec3.y, vec3.z])
}

fn is_wcs_normal(n: &[f64; 3], tol: &GeometricTolerance) -> bool {
    Vector3 {
        x: n[0],
        y: n[1],
        z: n[2],
    }
    .is_wcs_z_normal(tol)
}

fn canonical_handle(e: &Entity) -> Option<String> {
    if e.common.handle.0 != 0 {
        Some(format!("{:X}", e.common.handle.0))
    } else {
        None
    }
}

fn entity_layer(e: &Entity) -> String {
    if e.common.layer.is_empty() {
        "0".to_string()
    } else {
        e.common.layer.clone()
    }
}

fn entity_color(e: &Entity) -> Option<i16> {
    if e.common.color.is_by_layer() {
        None
    } else {
        e.common.color.index().map(|idx| idx as i16)
    }
}

/// Strips common AutoCAD MTEXT inline control sequences (`\P`, `{\...;...}`, `\L`, etc.)
/// while keeping caller aware that `raw_text` holds the unmodified source value.
pub fn strip_mtext_formatting(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '{' || ch == '}' {
            i += 1;
            continue;
        }
        if ch == '\\' && i + 1 < chars.len() {
            let next = chars[i + 1];
            match next {
                'P' | 'p' => {
                    out.push('\n');
                    i += 2;
                    continue;
                }
                '~' => {
                    out.push(' ');
                    i += 2;
                    continue;
                }
                '\\' | '{' | '}' => {
                    out.push(next);
                    i += 2;
                    continue;
                }
                'f' | 'F' | 'C' | 'c' | 'H' | 'h' | 'W' | 'w' | 'Q' | 'q' | 'T' | 't' | 'A'
                | 'a' | 'S' | 's' => {
                    i += 2;
                    while i < chars.len() && chars[i] != ';' && chars[i] != '}' {
                        i += 1;
                    }
                    if i < chars.len() && chars[i] == ';' {
                        i += 1;
                    }
                    continue;
                }
                'L' | 'l' | 'O' | 'o' | 'K' | 'k' => {
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

pub fn dxf_entity_type_name(e: &Entity) -> String {
    match &e.specific {
        EntityType::Line(_) => "LINE".to_string(),
        EntityType::Circle(_) => "CIRCLE".to_string(),
        EntityType::Arc(_) => "ARC".to_string(),
        EntityType::LwPolyline(_) => "LWPOLYLINE".to_string(),
        EntityType::Polyline(p) => {
            if (p.flags & 8) != 0 {
                "3DPOLY".to_string()
            } else {
                "POLYLINE".to_string()
            }
        }
        EntityType::Text(_) => "TEXT".to_string(),
        EntityType::MText(_) => "MTEXT".to_string(),
        EntityType::Insert(_) => "INSERT".to_string(),
        EntityType::Attribute(_) => "ATTRIB".to_string(),
        EntityType::AttributeDefinition(_) => "ATTDEF".to_string(),
        EntityType::RotatedDimension(_)
        | EntityType::RadialDimension(_)
        | EntityType::DiameterDimension(_)
        | EntityType::AngularThreePointDimension(_)
        | EntityType::OrdinateDimension(_) => "DIMENSION".to_string(),
        EntityType::Spline(_) => "SPLINE".to_string(),
        EntityType::Ellipse(_) => "ELLIPSE".to_string(),
        EntityType::Face3D(_) => "3DFACE".to_string(),
        EntityType::ModelPoint(_) => "POINT".to_string(),
        EntityType::Ray(_) => "RAY".to_string(),
        EntityType::XLine(_) => "XLINE".to_string(),
        EntityType::Solid(_) => "SOLID".to_string(),
        other => format!("{:?}", other)
            .split('(')
            .next()
            .unwrap_or("UNKNOWN")
            .to_ascii_uppercase(),
    }
}

/// Converts a single `dxf::entities::Entity` into `DxfCadEntity` in SI meters without flattening 3D Z or OCS.
pub fn convert_dxf_entity(
    e: &Entity,
    scale: f64,
    tol: &GeometricTolerance,
) -> Result<DxfCadEntity, DxfError> {
    let handle = canonical_handle(e);
    let layer = entity_layer(e);
    let color_index = entity_color(e);

    let (entity_type, coordinate_system, bbox, kind) = match &e.specific {
        EntityType::Line(line) => {
            let start = scaled_point(&line.p1, scale)?;
            let end = scaled_point(&line.p2, scale)?;
            let normal = validate_normal(&line.extrusion_direction)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let bbox = BoundingBox3::from_points([start, end]).ok();
            (
                "LINE".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Line {
                    start,
                    end,
                    thickness_m: line.thickness * scale,
                    normal,
                },
            )
        }
        EntityType::Circle(circle) => {
            let center = scaled_point(&circle.center, scale)?;
            let radius_m = circle.radius * scale;
            if !radius_m.is_finite() || radius_m <= 0.0 {
                return Err(DxfError::InvalidQuery(format!(
                    "circle handle={handle:?} has non-positive or non-finite radius {radius_m}"
                )));
            }
            let normal = validate_normal(&circle.normal)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let bbox = BoundingBox3::from_points([
                Point3::from_xyz_meters(
                    center.x.value() - radius_m,
                    center.y.value() - radius_m,
                    center.z.value(),
                )?,
                Point3::from_xyz_meters(
                    center.x.value() + radius_m,
                    center.y.value() + radius_m,
                    center.z.value(),
                )?,
            ])
            .ok();
            (
                "CIRCLE".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Circle {
                    center,
                    radius_m,
                    thickness_m: circle.thickness * scale,
                    normal,
                },
            )
        }
        EntityType::Arc(arc) => {
            let center = scaled_point(&arc.center, scale)?;
            let radius_m = arc.radius * scale;
            if !radius_m.is_finite() || radius_m <= 0.0 {
                return Err(DxfError::InvalidQuery(format!(
                    "arc handle={handle:?} has non-positive or non-finite radius {radius_m}"
                )));
            }
            let normal = validate_normal(&arc.normal)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let bbox = BoundingBox3::from_points([
                Point3::from_xyz_meters(
                    center.x.value() - radius_m,
                    center.y.value() - radius_m,
                    center.z.value(),
                )?,
                Point3::from_xyz_meters(
                    center.x.value() + radius_m,
                    center.y.value() + radius_m,
                    center.z.value(),
                )?,
            ])
            .ok();
            (
                "ARC".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Arc {
                    center,
                    radius_m,
                    start_angle_rad: arc.start_angle.to_radians(),
                    end_angle_rad: arc.end_angle.to_radians(),
                    thickness_m: arc.thickness * scale,
                    normal,
                },
            )
        }
        EntityType::LwPolyline(poly) => {
            let elevation_m = e.common.elevation * scale;
            let normal = validate_normal(&poly.extrusion_direction)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let mut vertices = Vec::with_capacity(poly.vertices.len());
            let mut pts = Vec::with_capacity(poly.vertices.len());
            for v in &poly.vertices {
                let x_m = v.x * scale;
                let y_m = v.y * scale;
                pts.push(Point3::from_xyz_meters(x_m, y_m, elevation_m)?);
                vertices.push(DxfVertex2D {
                    x_m,
                    y_m,
                    bulge: v.bulge,
                });
            }
            let bbox = BoundingBox3::from_points(pts).ok();
            (
                "LWPOLYLINE".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::LwPolyline {
                    vertices,
                    is_closed: poly.is_closed(),
                    elevation_m,
                    normal,
                },
            )
        }
        EntityType::Polyline(poly) => {
            let normal = validate_normal(&poly.normal)?;
            let elevation_m = poly.location.z * scale;
            let is_3d_flag = (poly.flags & 8) != 0;
            let is_mesh = (poly.flags & 16) != 0 || (poly.flags & 64) != 0;
            let polyline_type = if is_mesh {
                "polyface_or_mesh"
            } else if is_3d_flag {
                "3d_polyline"
            } else {
                "2d_polyline"
            }
            .to_string();
            let mut vertices = Vec::new();
            let mut pts = Vec::new();
            let mut any_nonzero_z = elevation_m.abs() > tol.linear.value();
            for v in poly.vertices() {
                let pt = scaled_point(&v.location, scale)?;
                if pt.z.value().abs() > tol.linear.value() {
                    any_nonzero_z = true;
                }
                pts.push(pt);
                vertices.push(DxfVertex3D {
                    x_m: pt.x.value(),
                    y_m: pt.y.value(),
                    z_m: pt.z.value(),
                    bulge: v.bulge,
                });
            }
            let is_3d = is_3d_flag || any_nonzero_z;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let bbox = BoundingBox3::from_points(pts).ok();
            (
                if is_3d_flag {
                    "3DPOLY".to_string()
                } else {
                    "POLYLINE".to_string()
                },
                coord_sys,
                bbox,
                DxfCadEntityKind::Polyline {
                    vertices,
                    is_closed: poly.is_closed(),
                    is_3d,
                    polyline_type,
                    elevation_m,
                    normal,
                },
            )
        }
        EntityType::Text(t) => {
            let location = scaled_point(&t.location, scale)?;
            let second = scaled_point(&t.second_alignment_point, scale)?;
            let alignment_point = if (second.x.value() - 0.0).abs() > 1e-12
                || (second.y.value() - 0.0).abs() > 1e-12
                || (second.z.value() - 0.0).abs() > 1e-12
            {
                Some(second)
            } else {
                None
            };
            let normal = validate_normal(&t.normal)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let bbox =
                BoundingBox3::from_points([Some(location), alignment_point].into_iter().flatten())
                    .ok();
            (
                "TEXT".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Text {
                    value: t.value.clone(),
                    location,
                    alignment_point,
                    height_m: t.text_height * scale,
                    rotation_deg: t.rotation,
                    style: t.text_style_name.clone(),
                    horizontal_justification: format!("{:?}", t.horizontal_text_justification),
                    vertical_justification: format!("{:?}", t.vertical_text_justification),
                    normal,
                },
            )
        }
        EntityType::MText(m) => {
            let insertion_point = scaled_point(&m.insertion_point, scale)?;
            let normal = validate_normal(&m.extrusion_direction)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let mut raw_text = m.extended_text.join("");
            raw_text.push_str(&m.text);
            let plain_text = strip_mtext_formatting(&raw_text);
            let bbox = BoundingBox3::from_points([insertion_point]).ok();
            (
                "MTEXT".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::MText {
                    raw_text,
                    plain_text,
                    insertion_point,
                    height_m: m.initial_text_height * scale,
                    reference_width_m: m.reference_rectangle_width * scale,
                    rotation_rad: m.rotation_angle,
                    attachment_point: format!("{:?}", m.attachment_point),
                    style: m.text_style_name.clone(),
                    normal,
                },
            )
        }
        EntityType::Insert(ins) => {
            let insertion_point = scaled_point(&ins.location, scale)?;
            let normal = validate_normal(&ins.extrusion_direction)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let mut attributes = Vec::new();
            let mut pts = vec![insertion_point];
            for att in ins.attributes() {
                let loc = scaled_point(&att.location, scale)?;
                pts.push(loc);
                attributes.push(DxfAttributeInfo {
                    tag: att.attribute_tag.clone(),
                    value: att.value.clone(),
                    location: loc,
                    height_m: att.text_height * scale,
                    rotation_deg: att.rotation,
                });
            }
            let bbox = BoundingBox3::from_points(pts).ok();
            (
                "INSERT".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Insert {
                    block_name: ins.name.clone(),
                    insertion_point,
                    scale: [ins.x_scale_factor, ins.y_scale_factor, ins.z_scale_factor],
                    rotation_deg: ins.rotation,
                    column_count: ins.column_count,
                    row_count: ins.row_count,
                    column_spacing_m: ins.column_spacing * scale,
                    row_spacing_m: ins.row_spacing * scale,
                    normal,
                    attributes,
                },
            )
        }
        EntityType::Attribute(att) => {
            let location = scaled_point(&att.location, scale)?;
            let bbox = BoundingBox3::from_points([location]).ok();
            (
                "ATTRIB".to_string(),
                "WCS".to_string(),
                bbox,
                DxfCadEntityKind::Attribute {
                    tag: att.attribute_tag.clone(),
                    value: att.value.clone(),
                    location,
                    height_m: att.text_height * scale,
                    rotation_deg: att.rotation,
                },
            )
        }
        EntityType::AttributeDefinition(attdef) => {
            let location = scaled_point(&attdef.location, scale)?;
            let bbox = BoundingBox3::from_points([location]).ok();
            (
                "ATTDEF".to_string(),
                "WCS".to_string(),
                bbox,
                DxfCadEntityKind::Attdef {
                    tag: attdef.text_tag.clone(),
                    prompt: attdef.prompt.clone(),
                    default_value: attdef.value.clone(),
                    location,
                    height_m: attdef.text_height * scale,
                    rotation_deg: attdef.rotation,
                },
            )
        }
        EntityType::RotatedDimension(dim) => build_dimension_entity(
            &dim.dimension_base,
            DxfDimensionSubtype::LinearOrAligned,
            "m",
            vec![
                scaled_point(&dim.insertion_point, scale)?,
                scaled_point(&dim.definition_point_2, scale)?,
                scaled_point(&dim.definition_point_3, scale)?,
            ],
            dim.rotation_angle,
            scale,
            tol,
            Some(
                scaled_point(&dim.definition_point_2, scale)?
                    .distance_to(&scaled_point(&dim.definition_point_3, scale)?)
                    .value(),
            ),
        )?,
        EntityType::RadialDimension(dim) => {
            let d1 = scaled_point(&dim.dimension_base.definition_point_1, scale)?;
            let d2 = scaled_point(&dim.definition_point_2, scale)?;
            build_dimension_entity(
                &dim.dimension_base,
                DxfDimensionSubtype::Radial,
                "m",
                vec![d2],
                0.0,
                scale,
                tol,
                Some(d1.distance_to(&d2).value()),
            )?
        }
        EntityType::DiameterDimension(dim) => {
            let d1 = scaled_point(&dim.dimension_base.definition_point_1, scale)?;
            let d2 = scaled_point(&dim.definition_point_2, scale)?;
            build_dimension_entity(
                &dim.dimension_base,
                DxfDimensionSubtype::Diameter,
                "m",
                vec![d2],
                0.0,
                scale,
                tol,
                Some(d1.distance_to(&d2).value()),
            )?
        }
        EntityType::AngularThreePointDimension(dim) => build_dimension_entity(
            &dim.dimension_base,
            DxfDimensionSubtype::Angular3Point,
            "rad",
            vec![
                scaled_point(&dim.definition_point_2, scale)?,
                scaled_point(&dim.definition_point_3, scale)?,
                scaled_point(&dim.definition_point_4, scale)?,
                scaled_point(&dim.definition_point_5, scale)?,
            ],
            0.0,
            1.0, // angular actual_measurement is already in radians in DXF (not scaled by length!)
            tol,
            None,
        )?,
        EntityType::OrdinateDimension(dim) => build_dimension_entity(
            &dim.dimension_base,
            DxfDimensionSubtype::Ordinate,
            "m",
            vec![
                scaled_point(&dim.definition_point_2, scale)?,
                scaled_point(&dim.definition_point_3, scale)?,
            ],
            0.0,
            scale,
            tol,
            None,
        )?,
        EntityType::Spline(sp) => {
            let normal = validate_normal(&sp.normal)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let mut control_points = Vec::with_capacity(sp.control_points.len());
            for p in &sp.control_points {
                control_points.push(scaled_point(p, scale)?);
            }
            let mut fit_points = Vec::with_capacity(sp.fit_points.len());
            for p in &sp.fit_points {
                fit_points.push(scaled_point(p, scale)?);
            }
            let bbox = BoundingBox3::from_points(
                control_points
                    .iter()
                    .copied()
                    .chain(fit_points.iter().copied()),
            )
            .ok();
            (
                "SPLINE".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Spline {
                    degree: sp.degree_of_curve,
                    flags: sp.flags,
                    is_closed: (sp.flags & 1) != 0,
                    is_periodic: (sp.flags & 2) != 0,
                    is_rational: (sp.flags & 4) != 0,
                    control_points,
                    fit_points,
                    knot_values: sp.knot_values.clone(),
                    weight_values: sp.weight_values.clone(),
                    normal,
                },
            )
        }
        EntityType::Ellipse(el) => {
            let center = scaled_point(&el.center, scale)?;
            let major_axis_m = [
                el.major_axis.x * scale,
                el.major_axis.y * scale,
                el.major_axis.z * scale,
            ];
            let normal = validate_normal(&el.normal)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            let major_len = (major_axis_m[0] * major_axis_m[0]
                + major_axis_m[1] * major_axis_m[1]
                + major_axis_m[2] * major_axis_m[2])
                .sqrt();
            let is_full_ellipse = (el.end_parameter - el.start_parameter - std::f64::consts::TAU)
                .abs()
                <= tol.angular_rad;
            let bbox = BoundingBox3::from_points([
                Point3::from_xyz_meters(
                    center.x.value() - major_len,
                    center.y.value() - major_len,
                    center.z.value() - major_len,
                )?,
                Point3::from_xyz_meters(
                    center.x.value() + major_len,
                    center.y.value() + major_len,
                    center.z.value() + major_len,
                )?,
            ])
            .ok();
            (
                "ELLIPSE".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Ellipse {
                    center,
                    major_axis_m,
                    minor_axis_ratio: el.minor_axis_ratio,
                    start_parameter: el.start_parameter,
                    end_parameter: el.end_parameter,
                    is_full_ellipse,
                    normal,
                },
            )
        }
        EntityType::Face3D(face) => {
            let corners = [
                scaled_point(&face.first_corner, scale)?,
                scaled_point(&face.second_corner, scale)?,
                scaled_point(&face.third_corner, scale)?,
                scaled_point(&face.fourth_corner, scale)?,
            ];
            let bbox = BoundingBox3::from_points(corners).ok();
            (
                "3DFACE".to_string(),
                "WCS".to_string(),
                bbox,
                DxfCadEntityKind::Face3d {
                    corners,
                    edge_flags: face.edge_flags,
                },
            )
        }
        EntityType::ModelPoint(pt) => {
            let location = scaled_point(&pt.location, scale)?;
            let bbox = BoundingBox3::from_points([location]).ok();
            (
                "POINT".to_string(),
                "WCS".to_string(),
                bbox,
                DxfCadEntityKind::PointEntity {
                    location,
                    thickness_m: pt.thickness * scale,
                },
            )
        }
        EntityType::Ray(ray) => {
            let base_point = scaled_point(&ray.start_point, scale)?;
            let direction_vector = validate_normal(&ray.unit_direction_vector)?;
            let bbox = BoundingBox3::from_points([base_point]).ok();
            (
                "RAY".to_string(),
                "WCS".to_string(),
                bbox,
                DxfCadEntityKind::Ray {
                    base_point,
                    direction_vector,
                },
            )
        }
        EntityType::XLine(xl) => {
            let base_point = scaled_point(&xl.first_point, scale)?;
            let direction_vector = validate_normal(&xl.unit_direction_vector)?;
            let bbox = BoundingBox3::from_points([base_point]).ok();
            (
                "XLINE".to_string(),
                "WCS".to_string(),
                bbox,
                DxfCadEntityKind::XLine {
                    base_point,
                    direction_vector,
                },
            )
        }
        EntityType::Solid(solid) => {
            let c0 = scaled_point(&solid.first_corner, scale)?;
            let c1 = scaled_point(&solid.second_corner, scale)?;
            let c2_raw = scaled_point(&solid.third_corner, scale)?;
            let c3_raw = scaled_point(&solid.fourth_corner, scale)?;
            let normal = validate_normal(&solid.extrusion_direction)?;
            let coord_sys = if is_wcs_normal(&normal, tol) {
                "WCS"
            } else {
                "OCS"
            }
            .to_string();
            // Un-swap DXF bowtie vertex order (0, 1, 3, 2) back into perimeter order; collapse triangle duplicate corner
            let corners = if c2_raw.distance_to(&c3_raw).value() <= 1e-9 {
                vec![c0, c1, c2_raw]
            } else {
                vec![c0, c1, c3_raw, c2_raw]
            };
            let bbox = BoundingBox3::from_points(corners.iter().copied()).ok();
            (
                "SOLID".to_string(),
                coord_sys,
                bbox,
                DxfCadEntityKind::Solid2d {
                    corners,
                    thickness_m: solid.thickness * scale,
                    normal,
                },
            )
        }
        other => {
            let tname = dxf_entity_type_name(e);
            (
                tname.clone(),
                "WCS".to_string(),
                None,
                DxfCadEntityKind::Unsupported {
                    entity_type: tname,
                    reason: format!(
                        "Entity '{}' ({:?}) is outside structured CAD primitives",
                        dxf_entity_type_name(e),
                        other
                    ),
                    raw_pairs: Vec::new(),
                },
            )
        }
    };

    Ok(DxfCadEntity {
        handle,
        entity_type,
        layer,
        color_index,
        coordinate_system,
        bbox,
        kind,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_dimension_entity(
    base: &dxf::entities::DimensionBase,
    subtype: DxfDimensionSubtype,
    measurement_unit: &str,
    definition_points: Vec<Point3>,
    rotation_deg: f64,
    measurement_scale: f64,
    tol: &GeometricTolerance,
    computed_measurement: Option<f64>,
) -> Result<(String, String, Option<BoundingBox3>, DxfCadEntityKind), DxfError> {
    let def1 = scaled_point(&base.definition_point_1, measurement_scale)?;
    let mid = scaled_point(&base.text_mid_point, measurement_scale)?;
    let normal = validate_normal(&base.normal)?;
    let coord_sys = if is_wcs_normal(&normal, tol) {
        "WCS"
    } else {
        "OCS"
    }
    .to_string();
    let trimmed_text = base.text.trim();
    let override_text = if trimmed_text.is_empty() || trimmed_text == "<>" {
        None
    } else {
        Some(base.text.clone())
    };
    let is_text_overridden = override_text.is_some();
    let actual_measurement = base.actual_measurement * measurement_scale;

    let mut all_pts = vec![def1, mid];
    all_pts.extend(definition_points.iter().copied());
    let bbox = BoundingBox3::from_points(all_pts).ok();

    Ok((
        "DIMENSION".to_string(),
        coord_sys,
        bbox,
        DxfCadEntityKind::Dimension {
            subtype,
            dimension_type_raw: format!("{:?}", base.dimension_type),
            actual_measurement,
            measurement_unit: measurement_unit.to_string(),
            computed_measurement,
            override_text,
            is_text_overridden,
            definition_point_1: def1,
            definition_points,
            text_mid_point: mid,
            dimension_style: base.dimension_style_name.clone(),
            block_name: base.block_name.clone(),
            rotation_deg,
            normal,
        },
    ))
}

/// Converts a raw scanned `HATCH` entity into `DxfCadEntity` in SI meters.
pub fn convert_raw_hatch(
    hatch: &RawHatchEntity,
    scale: f64,
    tol: &GeometricTolerance,
) -> Result<DxfCadEntity, DxfError> {
    let normal_vec = Vector3::new(hatch.normal[0], hatch.normal[1], hatch.normal[2])?;
    let coord_sys = if normal_vec.is_wcs_z_normal(tol) {
        "WCS"
    } else {
        "OCS"
    }
    .to_string();
    let bbox = match hatch.raw_bounds {
        Some((min_b, max_b)) => BoundingBox3::from_points([
            Point3::from_xyz_meters(min_b[0] * scale, min_b[1] * scale, min_b[2] * scale)?,
            Point3::from_xyz_meters(max_b[0] * scale, max_b[1] * scale, max_b[2] * scale)?,
        ])
        .ok(),
        None => None,
    };

    Ok(DxfCadEntity {
        handle: hatch.handle.clone(),
        entity_type: "HATCH".to_string(),
        layer: hatch.layer.clone(),
        color_index: hatch.color_index,
        coordinate_system: coord_sys,
        bbox,
        kind: DxfCadEntityKind::Hatch {
            pattern_name: hatch.pattern_name.clone(),
            solid_fill: hatch.solid_fill,
            associative: hatch.associative,
            hatch_style: hatch.hatch_style,
            angle_deg: hatch.angle_deg,
            scale_or_spacing: hatch.scale_or_spacing,
            elevation_m: hatch.elevation_raw * scale,
            boundary_loop_count: hatch.boundary_loop_count,
            seed_point_count: hatch.seed_point_count,
            normal: hatch.normal,
            raw_pairs: hatch.raw_pairs.clone(),
        },
    })
}

/// Extracts all block definitions in the DXF drawing (including raw HATCH entities inside blocks).
pub fn extract_block_definitions(
    drawing: &Drawing,
    scan: &RawDxfScan,
    scale: f64,
    tol: &GeometricTolerance,
    include_entities: bool,
) -> Result<Vec<DxfBlockDefinition>, DxfError> {
    let mut blocks = Vec::new();
    for b in drawing.blocks() {
        let mut counts_by_type: BTreeMap<String, usize> = BTreeMap::new();
        let mut attribute_definitions = Vec::new();
        let mut nested_names = BTreeSet::new();
        let mut entities = Vec::new();

        for ent in &b.entities {
            let cad_ent = convert_dxf_entity(ent, scale, tol)?;
            if crate::raw_scan::classify_dxf_entity(&cad_ent.entity_type, scan.is_ascii)
                == crate::raw_scan::DxfEntitySupportClass::UnsupportedRawPreserved
            {
                continue;
            }
            *counts_by_type
                .entry(cad_ent.entity_type.clone())
                .or_insert(0) += 1;
            match &cad_ent.kind {
                DxfCadEntityKind::Attdef {
                    tag,
                    prompt,
                    default_value,
                    location,
                    height_m,
                    rotation_deg,
                } => {
                    attribute_definitions.push(DxfAttributeDefinitionInfo {
                        tag: tag.clone(),
                        prompt: prompt.clone(),
                        default_value: default_value.clone(),
                        location: *location,
                        height_m: *height_m,
                        rotation_deg: *rotation_deg,
                    });
                }
                DxfCadEntityKind::Insert { block_name, .. } => {
                    nested_names.insert(block_name.clone());
                }
                _ => {}
            }
            if include_entities {
                entities.push(cad_ent);
            }
        }

        if let Some(raw_hatches) = scan.block_hatches.get(&b.name) {
            for h in raw_hatches {
                let cad_ent = convert_raw_hatch(h, scale, tol)?;
                *counts_by_type
                    .entry(cad_ent.entity_type.clone())
                    .or_insert(0) += 1;
                if include_entities {
                    entities.push(cad_ent);
                }
            }
        }

        if let Some(raw_unsup) = scan.block_unsupported.get(&b.name) {
            for u in raw_unsup {
                let cad_ent = crate::query::convert_raw_preserved(u);
                *counts_by_type
                    .entry(cad_ent.entity_type.clone())
                    .or_insert(0) += 1;
                if include_entities {
                    entities.push(cad_ent);
                }
            }
        }

        let entity_count: usize = counts_by_type.values().sum();
        let xref_path = if b.xref_path_name.trim().is_empty() {
            None
        } else {
            Some(b.xref_path_name.clone())
        };
        let description = if b.description.trim().is_empty() {
            None
        } else {
            Some(b.description.clone())
        };

        blocks.push(DxfBlockDefinition {
            name: b.name.clone(),
            layer: if b.layer.is_empty() {
                "0".to_string()
            } else {
                b.layer.clone()
            },
            base_point: scaled_point(&b.base_point, scale)?,
            is_anonymous: (b.flags & 1) != 0 || b.name.starts_with('*'),
            is_xref: (b.flags & 4) != 0 || xref_path.is_some(),
            xref_path,
            description,
            is_in_paperspace: b.is_in_paperspace,
            entity_count,
            counts_by_type,
            attribute_definitions,
            nested_block_names: nested_names.into_iter().collect(),
            entities,
        });
    }
    blocks.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(blocks)
}

/// Expands nested block references with explicit cycle detection (`max_depth` bounded)
/// so cyclic definitions like `A -> B -> A` fail safely instead of recursing infinitely.
pub fn expand_block_hierarchy_checked(
    blocks: &[DxfBlockDefinition],
    root_block_name: &str,
    max_depth: usize,
) -> Result<Vec<String>, DxfError> {
    let lookup: BTreeMap<&str, &DxfBlockDefinition> =
        blocks.iter().map(|b| (b.name.as_str(), b)).collect();
    let mut visited_order = Vec::new();
    let mut active_stack = Vec::new();
    dfs_block_dependencies(
        &lookup,
        root_block_name,
        max_depth,
        &mut active_stack,
        &mut visited_order,
    )?;
    Ok(visited_order)
}

fn dfs_block_dependencies(
    lookup: &BTreeMap<&str, &DxfBlockDefinition>,
    current: &str,
    remaining_depth: usize,
    active_stack: &mut Vec<String>,
    visited_order: &mut Vec<String>,
) -> Result<(), DxfError> {
    if let Some(pos) = active_stack.iter().position(|n| n == current) {
        let mut cycle_path = active_stack[pos..].to_vec();
        cycle_path.push(current.to_string());
        return Err(DxfError::CyclicBlockReference { cycle_path });
    }
    if remaining_depth == 0 {
        return Err(DxfError::InvalidQuery(format!(
            "block nesting depth exceeded limit while expanding '{current}'"
        )));
    }
    active_stack.push(current.to_string());
    if !visited_order.iter().any(|n| n == current) {
        visited_order.push(current.to_string());
    }
    if let Some(block) = lookup.get(current) {
        for child in &block.nested_block_names {
            dfs_block_dependencies(
                lookup,
                child,
                remaining_depth - 1,
                active_stack,
                visited_order,
            )?;
        }
    }
    active_stack.pop();
    Ok(())
}
