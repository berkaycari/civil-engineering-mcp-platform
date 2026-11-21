//! 2D CAD Topology, Curve Solvers, Intersections, OSNAP Extraction, and Spatial QA (`CAD-X1`).
//!
//! Pure domain 2D planar algorithms shared across `cemp-dxf` and `cemp-mcp` with strict
//! finiteness checks and deterministic tolerances. Coordinates are unit-consistent (meters or
//! consistent drawing units).

use crate::error::GeometryError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

/// Lightweight finite 2D point in planar coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pt2 {
    pub x: f64,
    pub y: f64,
}

impl Pt2 {
    pub fn new(x: f64, y: f64) -> Result<Self, GeometryError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(GeometryError::NonFiniteCoordinate { x, y });
        }
        Ok(Self { x, y })
    }

    pub fn dist(self, other: Self) -> f64 {
        (other.x - self.x).hypot(other.y - self.y)
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    pub fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    pub fn scale(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
        }
    }

    pub fn norm(self) -> f64 {
        self.x.hypot(self.y)
    }
}

/// 2D polyline vertex with optional bulge ($b = \tan(\Delta\theta / 4)$).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vertex2d {
    pub x: f64,
    pub y: f64,
    pub bulge: f64,
}

/// Unified 2D curve primitive used by CAD-X1 topology solvers and QA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Curve2d {
    Line {
        start: Pt2,
        end: Pt2,
    },
    Circle {
        center: Pt2,
        radius: f64,
    },
    Arc {
        center: Pt2,
        radius: f64,
        start_angle_rad: f64,
        end_angle_rad: f64,
    },
    LwPolyline {
        vertices: Vec<Vertex2d>,
        closed: bool,
    },
    Ellipse {
        center: Pt2,
        major_axis: Pt2,
        radius_ratio: f64,
        start_angle_rad: f64,
        end_angle_rad: f64,
    },
    Ray {
        base: Pt2,
        dir: Pt2,
    },
    XLine {
        base: Pt2,
        dir: Pt2,
    },
    Spline {
        fit_points: Vec<Pt2>,
        control_points: Vec<Pt2>,
        closed: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtendMode {
    None,
    ExtendFirst,
    ExtendBoth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntersectionKind2d {
    OnBothOperands,
    Extended,
    Tangent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveIntersection2d {
    pub point: Pt2,
    pub kind: IntersectionKind2d,
    pub param_a: Option<f64>,
    pub param_b: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsnapKind {
    Endpoint,
    Midpoint,
    Center,
    Quadrant,
    Nearest,
    Perpendicular,
    Tangent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OsnapPoint2d {
    pub kind: OsnapKind,
    pub point: Pt2,
    pub tangent_deg: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TrimResult2d {
    Modified(Curve2d),
    Split(Vec<Curve2d>),
    Erased,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndSelector {
    NearestToPick,
    Start,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilletOutput2d {
    pub intersection_point: Pt2,
    pub first_trimmed: Option<(Pt2, Pt2)>,
    pub second_trimmed: Option<(Pt2, Pt2)>,
    pub fillet_arc: Option<Curve2d>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChamferOutput2d {
    pub intersection_point: Pt2,
    pub first_trimmed: Option<(Pt2, Pt2)>,
    pub second_trimmed: Option<(Pt2, Pt2)>,
    pub chamfer_line: (Pt2, Pt2),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform2d {
    pub translation_x: f64,
    pub translation_y: f64,
    pub rotation_center_x: f64,
    pub rotation_center_y: f64,
    pub rotation_deg: f64,
}

pub fn norm_angle_0_2pi(mut a: f64) -> f64 {
    a %= TAU;
    if a < 0.0 {
        a += TAU;
    }
    if (a - TAU).abs() < 1e-12 {
        0.0
    } else {
        a
    }
}

pub fn angle_in_ccw_arc(angle: f64, start: f64, end: f64, tol_rad: f64) -> bool {
    let a = norm_angle_0_2pi(angle);
    let s = norm_angle_0_2pi(start);
    let e = norm_angle_0_2pi(end);
    let sweep = if (e - s).abs() <= tol_rad {
        TAU
    } else if e > s {
        e - s
    } else {
        (TAU - s) + e
    };
    let rel = norm_angle_0_2pi(a - s);
    rel <= sweep + tol_rad || (TAU - rel) <= tol_rad
}

pub fn arc_sweep_ccw(start: f64, end: f64) -> f64 {
    let s = norm_angle_0_2pi(start);
    let e = norm_angle_0_2pi(end);
    let diff = e - s;
    if diff > 1e-12 {
        diff
    } else if diff < -1e-12 {
        TAU + diff
    } else {
        TAU
    }
}

/// Converts a bulge segment `v0 -> v1` (`b = v0.bulge`) into `(center, radius, start_rad, end_rad)` when `|b| > 1e-9`.
pub fn bulge_segment_to_arc(v0: Vertex2d, v1: Vertex2d) -> Option<(Pt2, f64, f64, f64)> {
    let b = v0.bulge;
    if !b.is_finite() || b.abs() <= 1e-9 {
        return None;
    }
    let dx = v1.x - v0.x;
    let dy = v1.y - v0.y;
    let chord = dx.hypot(dy);
    if chord <= 1e-12 {
        return None;
    }
    let radius = chord * (1.0 + b * b) / (4.0 * b.abs());
    let offset = chord * (1.0 - b * b) / (4.0 * b);
    let mx = 0.5 * (v0.x + v1.x);
    let my = 0.5 * (v0.y + v1.y);
    let cx = mx - (dy / chord) * offset;
    let cy = my + (dx / chord) * offset;
    let a0 = norm_angle_0_2pi((v0.y - cy).atan2(v0.x - cx));
    let a1 = norm_angle_0_2pi((v1.y - cy).atan2(v1.x - cx));
    let (start_angle_rad, end_angle_rad) = if b > 0.0 { (a0, a1) } else { (a1, a0) };
    Some((Pt2 { x: cx, y: cy }, radius, start_angle_rad, end_angle_rad))
}

/// Explodes an `LwPolyline` into atomic `Line` and `Arc` `Curve2d` segments.
pub fn polyline_to_atomic_curves(vertices: &[Vertex2d], closed: bool) -> Vec<Curve2d> {
    let n = vertices.len();
    if n < 2 {
        return Vec::new();
    }
    let seg_count = if closed { n } else { n - 1 };
    let mut out = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let a = vertices[i];
        let b = vertices[(i + 1) % n];
        if (b.x - a.x).hypot(b.y - a.y) <= 1e-12 {
            continue;
        }
        if let Some((center, radius, sa, ea)) = bulge_segment_to_arc(a, b) {
            out.push(Curve2d::Arc {
                center,
                radius,
                start_angle_rad: sa,
                end_angle_rad: ea,
            });
        } else {
            out.push(Curve2d::Line {
                start: Pt2 { x: a.x, y: a.y },
                end: Pt2 { x: b.x, y: b.y },
            });
        }
    }
    out
}

#[derive(Clone, Copy)]
enum AtomicSeg {
    Line {
        p0: Pt2,
        p1: Pt2,
        extend_start: bool,
        extend_end: bool,
    },
    Circle {
        center: Pt2,
        radius: f64,
        start_rad: f64,
        end_rad: f64,
        is_full: bool,
    },
}

fn decompose_curve_for_intersection(curve: &Curve2d, extend: bool) -> Vec<AtomicSeg> {
    match curve {
        Curve2d::Line { start, end } => vec![AtomicSeg::Line {
            p0: *start,
            p1: *end,
            extend_start: extend,
            extend_end: extend,
        }],
        Curve2d::Ray { base, dir } => {
            let len = dir.norm();
            if len <= 1e-12 {
                vec![]
            } else {
                let u = dir.scale(1.0 / len);
                vec![AtomicSeg::Line {
                    p0: *base,
                    p1: base.add(u),
                    extend_start: false,
                    extend_end: true,
                }]
            }
        }
        Curve2d::XLine { base, dir } => {
            let len = dir.norm();
            if len <= 1e-12 {
                vec![]
            } else {
                let u = dir.scale(1.0 / len);
                vec![AtomicSeg::Line {
                    p0: *base,
                    p1: base.add(u),
                    extend_start: true,
                    extend_end: true,
                }]
            }
        }
        Curve2d::Circle { center, radius } => vec![AtomicSeg::Circle {
            center: *center,
            radius: *radius,
            start_rad: 0.0,
            end_rad: TAU,
            is_full: true,
        }],
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => vec![AtomicSeg::Circle {
            center: *center,
            radius: *radius,
            start_rad: *start_angle_rad,
            end_rad: *end_angle_rad,
            is_full: extend,
        }],
        Curve2d::LwPolyline { vertices, closed } => {
            let mut segs = Vec::new();
            for sub in polyline_to_atomic_curves(vertices, *closed) {
                segs.extend(decompose_curve_for_intersection(&sub, false));
            }
            if extend && !*closed && !segs.is_empty() {
                if let Some(AtomicSeg::Line {
                    ref mut extend_start,
                    ..
                }) = segs.first_mut()
                {
                    *extend_start = true;
                }
                if let Some(AtomicSeg::Line {
                    ref mut extend_end, ..
                }) = segs.last_mut()
                {
                    *extend_end = true;
                }
            }
            segs
        }
        Curve2d::Ellipse {
            center,
            major_axis,
            radius_ratio,
            start_angle_rad,
            end_angle_rad,
        } => {
            let pts = sample_ellipse_points(
                *center,
                *major_axis,
                *radius_ratio,
                *start_angle_rad,
                *end_angle_rad,
                64,
            );
            pts.windows(2)
                .map(|w| AtomicSeg::Line {
                    p0: w[0],
                    p1: w[1],
                    extend_start: false,
                    extend_end: false,
                })
                .collect()
        }
        Curve2d::Spline {
            fit_points,
            control_points,
            closed,
        } => {
            let src = if fit_points.len() >= 2 {
                fit_points
            } else {
                control_points
            };
            if src.len() < 2 {
                return Vec::new();
            }
            let mut segs: Vec<AtomicSeg> = src
                .windows(2)
                .map(|w| AtomicSeg::Line {
                    p0: w[0],
                    p1: w[1],
                    extend_start: false,
                    extend_end: false,
                })
                .collect();
            if *closed && src.len() >= 3 {
                segs.push(AtomicSeg::Line {
                    p0: *src.last().unwrap(),
                    p1: src[0],
                    extend_start: false,
                    extend_end: false,
                });
            }
            segs
        }
    }
}

pub fn sample_ellipse_points(
    center: Pt2,
    major_axis: Pt2,
    radius_ratio: f64,
    start_rad: f64,
    end_rad: f64,
    steps: usize,
) -> Vec<Pt2> {
    let maj_len = major_axis.norm();
    if maj_len <= 1e-12 || steps == 0 {
        return Vec::new();
    }
    let ux = major_axis.x / maj_len;
    let uy = major_axis.y / maj_len;
    let vx = -uy;
    let vy = ux;
    let b_len = maj_len * radius_ratio;
    let sweep = if (end_rad - start_rad).abs() >= TAU - 1e-9 || (end_rad - start_rad).abs() <= 1e-9
    {
        TAU
    } else {
        arc_sweep_ccw(start_rad, end_rad)
    };
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = start_rad + sweep * (i as f64) / (steps as f64);
        let (st, ct) = t.sin_cos();
        let x = center.x + maj_len * ct * ux + b_len * st * vx;
        let y = center.y + maj_len * ct * uy + b_len * st * vy;
        pts.push(Pt2 { x, y });
    }
    pts
}

fn line_param_valid(t: f64, len: f64, ext_s: bool, ext_e: bool, tol: f64) -> bool {
    let eps = if len > 1e-12 { tol / len } else { tol };
    (ext_s || t >= -eps) && (ext_e || t <= 1.0 + eps)
}

fn intersect_atomic_segs(
    a: AtomicSeg,
    b: AtomicSeg,
    tol: f64,
) -> Vec<(Pt2, IntersectionKind2d, Option<f64>, Option<f64>)> {
    let mut hits = Vec::new();
    match (a, b) {
        (
            AtomicSeg::Line {
                p0: a0,
                p1: a1,
                extend_start: aes,
                extend_end: aee,
            },
            AtomicSeg::Line {
                p0: b0,
                p1: b1,
                extend_start: bes,
                extend_end: bee,
            },
        ) => {
            let da = a1.sub(a0);
            let db = b1.sub(b0);
            let la = da.norm();
            let lb = db.norm();
            if la <= 1e-12 || lb <= 1e-12 {
                return hits;
            }
            let denom = da.cross(db);
            if denom.abs() <= 1e-12 * la * lb {
                return hits;
            }
            let diff = b0.sub(a0);
            let t = diff.cross(db) / denom;
            let u = diff.cross(da) / denom;
            if line_param_valid(t, la, aes, aee, tol) && line_param_valid(u, lb, bes, bee, tol) {
                let on_a = t >= -(tol / la) && t <= 1.0 + (tol / la);
                let on_b = u >= -(tol / lb) && u <= 1.0 + (tol / lb);
                let kind = if on_a && on_b {
                    IntersectionKind2d::OnBothOperands
                } else {
                    IntersectionKind2d::Extended
                };
                hits.push((a0.add(da.scale(t)), kind, Some(t), Some(u)));
            }
        }
        (
            AtomicSeg::Line {
                p0,
                p1,
                extend_start: aes,
                extend_end: aee,
            },
            AtomicSeg::Circle {
                center,
                radius,
                start_rad,
                end_rad,
                is_full,
            },
        ) => {
            let d = p1.sub(p0);
            let len = d.norm();
            if len <= 1e-12 || radius <= 1e-12 {
                return hits;
            }
            let u = d.scale(1.0 / len);
            let f = p0.sub(center);
            let b_coef = f.dot(u);
            let c_coef = f.dot(f) - radius * radius;
            let disc = b_coef * b_coef - c_coef;
            let eps_r = tol * radius.max(1.0);
            if disc < -2.0 * eps_r {
                return hits;
            }
            let tol_rad = tol / radius.max(1.0);
            if disc.abs() <= 2.0 * eps_r {
                let s = -b_coef;
                let t = s / len;
                let pt = p0.add(u.scale(s));
                let ang = norm_angle_0_2pi((pt.y - center.y).atan2(pt.x - center.x));
                let on_seg = t >= -(tol / len) && t <= 1.0 + (tol / len);
                let valid_line = line_param_valid(t, len, aes, aee, tol);
                let valid_arc = is_full || angle_in_ccw_arc(ang, start_rad, end_rad, tol_rad);
                if valid_line && valid_arc {
                    let kind = if on_seg
                        && (is_full || angle_in_ccw_arc(ang, start_rad, end_rad, tol_rad))
                    {
                        IntersectionKind2d::Tangent
                    } else {
                        IntersectionKind2d::Extended
                    };
                    hits.push((pt, kind, Some(t), Some(ang)));
                }
            } else {
                let root = disc.sqrt();
                for s in [-b_coef - root, -b_coef + root] {
                    let t = s / len;
                    let pt = p0.add(u.scale(s));
                    let ang = norm_angle_0_2pi((pt.y - center.y).atan2(pt.x - center.x));
                    if line_param_valid(t, len, aes, aee, tol)
                        && (is_full || angle_in_ccw_arc(ang, start_rad, end_rad, tol_rad))
                    {
                        let on_seg = t >= -(tol / len) && t <= 1.0 + (tol / len);
                        let kind = if on_seg {
                            IntersectionKind2d::OnBothOperands
                        } else {
                            IntersectionKind2d::Extended
                        };
                        hits.push((pt, kind, Some(t), Some(ang)));
                    }
                }
            }
        }
        (c @ AtomicSeg::Circle { .. }, l @ AtomicSeg::Line { .. }) => {
            for (pt, kind, pa, pb) in intersect_atomic_segs(l, c, tol) {
                hits.push((pt, kind, pb, pa));
            }
        }
        (
            AtomicSeg::Circle {
                center: c1,
                radius: r1,
                start_rad: s1,
                end_rad: e1,
                is_full: f1,
            },
            AtomicSeg::Circle {
                center: c2,
                radius: r2,
                start_rad: s2,
                end_rad: e2,
                is_full: f2,
            },
        ) => {
            let delta = c2.sub(c1);
            let d = delta.norm();
            if d <= tol || d > r1 + r2 + tol || d < (r1 - r2).abs() - tol {
                return hits;
            }
            let along = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
            let h_sq = r1 * r1 - along * along;
            let ex = delta.scale(1.0 / d);
            let ey = Pt2 { x: -ex.y, y: ex.x };
            let base = c1.add(ex.scale(along));
            let t1_tol = tol / r1.max(1.0);
            let t2_tol = tol / r2.max(1.0);
            let candidates = if h_sq <= tol * r1.max(r2) {
                vec![(base, true)]
            } else {
                let h = h_sq.max(0.0).sqrt();
                vec![
                    (base.add(ey.scale(h)), false),
                    (base.sub(ey.scale(h)), false),
                ]
            };
            for (pt, is_tan) in candidates {
                let a1 = norm_angle_0_2pi((pt.y - c1.y).atan2(pt.x - c1.x));
                let a2 = norm_angle_0_2pi((pt.y - c2.y).atan2(pt.x - c2.x));
                if (f1 || angle_in_ccw_arc(a1, s1, e1, t1_tol))
                    && (f2 || angle_in_ccw_arc(a2, s2, e2, t2_tol))
                {
                    hits.push((
                        pt,
                        if is_tan {
                            IntersectionKind2d::Tangent
                        } else {
                            IntersectionKind2d::OnBothOperands
                        },
                        Some(a1),
                        Some(a2),
                    ));
                }
            }
        }
    }
    hits
}

/// Computes exact 2D intersections between two curves (`#76`).
pub fn compute_curve_intersections_2d(
    first: &Curve2d,
    second: &Curve2d,
    extend: ExtendMode,
    tol: f64,
) -> Result<Vec<CurveIntersection2d>, GeometryError> {
    let ext_a = matches!(extend, ExtendMode::ExtendFirst | ExtendMode::ExtendBoth);
    let ext_b = matches!(extend, ExtendMode::ExtendBoth);
    let segs_a = decompose_curve_for_intersection(first, ext_a);
    let segs_b = decompose_curve_for_intersection(second, ext_b);
    let mut out: Vec<CurveIntersection2d> = Vec::new();
    let dedup_tol = tol.max(1e-6);

    for sa in &segs_a {
        for sb in &segs_b {
            for (pt, kind, pa, pb) in intersect_atomic_segs(*sa, *sb, tol) {
                if !out
                    .iter()
                    .any(|prev| prev.point.dist(pt) <= dedup_tol && prev.kind == kind)
                {
                    out.push(CurveIntersection2d {
                        point: pt,
                        kind,
                        param_a: pa,
                        param_b: pb,
                    });
                }
            }
        }
    }
    Ok(out)
}

/// Extracts exact 2D OSNAP points for a curve (`#76`).
pub fn extract_osnap_points_2d(
    curve: &Curve2d,
    kinds: &[OsnapKind],
    reference_point: Option<Pt2>,
    _tol: f64,
) -> Result<Vec<OsnapPoint2d>, GeometryError> {
    let want = |k: OsnapKind| kinds.is_empty() || kinds.contains(&k);
    let mut out = Vec::new();
    match curve {
        Curve2d::Line { start, end } => {
            let deg = (end.y - start.y).atan2(end.x - start.x).to_degrees();
            if want(OsnapKind::Endpoint) {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Endpoint,
                    point: *start,
                    tangent_deg: Some(deg),
                });
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Endpoint,
                    point: *end,
                    tangent_deg: Some(deg),
                });
            }
            if want(OsnapKind::Midpoint) {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Midpoint,
                    point: Pt2 {
                        x: 0.5 * (start.x + end.x),
                        y: 0.5 * (start.y + end.y),
                    },
                    tangent_deg: Some(deg),
                });
            }
            if let Some(ref_pt) = reference_point {
                let d = end.sub(*start);
                let len_sq = d.dot(d);
                if len_sq > 1e-12 {
                    let t_unclamped = ref_pt.sub(*start).dot(d) / len_sq;
                    if want(OsnapKind::Perpendicular) && (0.0..=1.0).contains(&t_unclamped) {
                        out.push(OsnapPoint2d {
                            kind: OsnapKind::Perpendicular,
                            point: start.add(d.scale(t_unclamped)),
                            tangent_deg: Some(deg),
                        });
                    }
                    if want(OsnapKind::Nearest) {
                        let tc = t_unclamped.clamp(0.0, 1.0);
                        out.push(OsnapPoint2d {
                            kind: OsnapKind::Nearest,
                            point: start.add(d.scale(tc)),
                            tangent_deg: Some(deg),
                        });
                    }
                }
            }
        }
        Curve2d::Circle { center, radius } => {
            if want(OsnapKind::Center) {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Center,
                    point: *center,
                    tangent_deg: None,
                });
            }
            if want(OsnapKind::Quadrant) {
                for (dx, dy, td) in [
                    (*radius, 0.0, 90.0),
                    (0.0, *radius, 180.0),
                    (-*radius, 0.0, 270.0),
                    (0.0, -*radius, 0.0),
                ] {
                    out.push(OsnapPoint2d {
                        kind: OsnapKind::Quadrant,
                        point: Pt2 {
                            x: center.x + dx,
                            y: center.y + dy,
                        },
                        tangent_deg: Some(td),
                    });
                }
            }
            if let Some(ref_pt) = reference_point {
                let v = ref_pt.sub(*center);
                let dist = v.norm();
                if dist > 1e-12 {
                    let u = v.scale(1.0 / dist);
                    if want(OsnapKind::Nearest) {
                        out.push(OsnapPoint2d {
                            kind: OsnapKind::Nearest,
                            point: center.add(u.scale(*radius)),
                            tangent_deg: Some((-u.x).atan2(u.y).to_degrees()),
                        });
                    }
                    if want(OsnapKind::Perpendicular) {
                        out.push(OsnapPoint2d {
                            kind: OsnapKind::Perpendicular,
                            point: center.add(u.scale(*radius)),
                            tangent_deg: None,
                        });
                        out.push(OsnapPoint2d {
                            kind: OsnapKind::Perpendicular,
                            point: center.sub(u.scale(*radius)),
                            tangent_deg: None,
                        });
                    }
                    if want(OsnapKind::Tangent) && dist > *radius + 1e-9 {
                        let base_ang = v.y.atan2(v.x);
                        let alpha = (*radius / dist).clamp(-1.0, 1.0).acos();
                        for a in [base_ang + alpha, base_ang - alpha] {
                            let pt = Pt2 {
                                x: center.x + radius * a.cos(),
                                y: center.y + radius * a.sin(),
                            };
                            out.push(OsnapPoint2d {
                                kind: OsnapKind::Tangent,
                                point: pt,
                                tangent_deg: Some((a + PI * 0.5).to_degrees()),
                            });
                        }
                    }
                }
            }
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            let p0 = Pt2 {
                x: center.x + radius * start_angle_rad.cos(),
                y: center.y + radius * start_angle_rad.sin(),
            };
            let p1 = Pt2 {
                x: center.x + radius * end_angle_rad.cos(),
                y: center.y + radius * end_angle_rad.sin(),
            };
            if want(OsnapKind::Endpoint) {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Endpoint,
                    point: p0,
                    tangent_deg: Some((*start_angle_rad + PI * 0.5).to_degrees()),
                });
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Endpoint,
                    point: p1,
                    tangent_deg: Some((*end_angle_rad + PI * 0.5).to_degrees()),
                });
            }
            if want(OsnapKind::Midpoint) {
                let mid_ang = norm_angle_0_2pi(
                    *start_angle_rad + 0.5 * arc_sweep_ccw(*start_angle_rad, *end_angle_rad),
                );
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Midpoint,
                    point: Pt2 {
                        x: center.x + radius * mid_ang.cos(),
                        y: center.y + radius * mid_ang.sin(),
                    },
                    tangent_deg: Some((mid_ang + PI * 0.5).to_degrees()),
                });
            }
            if want(OsnapKind::Center) {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Center,
                    point: *center,
                    tangent_deg: None,
                });
            }
            if want(OsnapKind::Quadrant) {
                for qa in [0.0, PI * 0.5, PI, 1.5 * PI] {
                    if angle_in_ccw_arc(qa, *start_angle_rad, *end_angle_rad, 1e-6) {
                        out.push(OsnapPoint2d {
                            kind: OsnapKind::Quadrant,
                            point: Pt2 {
                                x: center.x + radius * qa.cos(),
                                y: center.y + radius * qa.sin(),
                            },
                            tangent_deg: Some((qa + PI * 0.5).to_degrees()),
                        });
                    }
                }
            }
        }
        Curve2d::LwPolyline { vertices, closed } => {
            if want(OsnapKind::Endpoint) {
                for v in vertices {
                    out.push(OsnapPoint2d {
                        kind: OsnapKind::Endpoint,
                        point: Pt2 { x: v.x, y: v.y },
                        tangent_deg: None,
                    });
                }
            }
            if want(OsnapKind::Midpoint) {
                for seg in polyline_to_atomic_curves(vertices, *closed) {
                    out.extend(extract_osnap_points_2d(
                        &seg,
                        &[OsnapKind::Midpoint],
                        None,
                        _tol,
                    )?);
                }
            }
        }
        Curve2d::Ellipse {
            center,
            major_axis,
            radius_ratio,
            start_angle_rad,
            end_angle_rad,
        } => {
            if want(OsnapKind::Center) {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Center,
                    point: *center,
                    tangent_deg: None,
                });
            }
            if want(OsnapKind::Quadrant) && (end_angle_rad - start_angle_rad).abs() >= TAU - 1e-6 {
                let minor_axis = Pt2 {
                    x: -major_axis.y * radius_ratio,
                    y: major_axis.x * radius_ratio,
                };
                for p in [
                    center.add(*major_axis),
                    center.sub(*major_axis),
                    center.add(minor_axis),
                    center.sub(minor_axis),
                ] {
                    out.push(OsnapPoint2d {
                        kind: OsnapKind::Quadrant,
                        point: p,
                        tangent_deg: None,
                    });
                }
            }
        }
        Curve2d::Ray { base, .. } | Curve2d::XLine { base, .. } => {
            if want(OsnapKind::Endpoint) {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Endpoint,
                    point: *base,
                    tangent_deg: None,
                });
            }
        }
        Curve2d::Spline {
            fit_points,
            control_points,
            ..
        } => {
            let pts = if fit_points.len() >= 2 {
                fit_points
            } else {
                control_points
            };
            if want(OsnapKind::Endpoint) && pts.len() >= 2 {
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Endpoint,
                    point: pts[0],
                    tangent_deg: None,
                });
                out.push(OsnapPoint2d {
                    kind: OsnapKind::Endpoint,
                    point: *pts.last().unwrap(),
                    tangent_deg: None,
                });
            }
        }
    }
    Ok(out)
}

/// Evaluates curve point at distance `dist` along `LINE`, `ARC`, `CIRCLE`, or `LWPOLYLINE`.
pub fn curve_point_and_tangent_at_dist(
    curve: &Curve2d,
    dist: f64,
) -> Result<(Pt2, f64), GeometryError> {
    if !dist.is_finite() || dist < -1e-9 {
        return Err(GeometryError::InvalidMeasurement(
            "distance must be non-negative".into(),
        ));
    }
    match curve {
        Curve2d::Line { start, end } => {
            let d = end.sub(*start);
            let len = d.norm();
            if len <= 1e-12 {
                return Err(GeometryError::DegenerateLineSegment {
                    length: len,
                    min_length: 1e-12,
                });
            }
            let t = (dist / len).clamp(0.0, 1.0);
            Ok((start.add(d.scale(t)), d.y.atan2(d.x).to_degrees()))
        }
        Curve2d::Circle { center, radius } => {
            let ang = norm_angle_0_2pi(dist / radius);
            Ok((
                Pt2 {
                    x: center.x + radius * ang.cos(),
                    y: center.y + radius * ang.sin(),
                },
                (ang + PI * 0.5).to_degrees(),
            ))
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
            let ang = start_angle_rad + (dist / radius).clamp(0.0, sweep);
            Ok((
                Pt2 {
                    x: center.x + radius * ang.cos(),
                    y: center.y + radius * ang.sin(),
                },
                (ang + PI * 0.5).to_degrees(),
            ))
        }
        Curve2d::LwPolyline { vertices, closed } => {
            let segs = polyline_to_atomic_curves(vertices, *closed);
            let mut rem = dist.max(0.0);
            for (idx, seg) in segs.iter().enumerate() {
                let seg_len = curve_length_2d(seg);
                if rem <= seg_len + 1e-9 || idx + 1 == segs.len() {
                    return curve_point_and_tangent_at_dist(seg, rem.min(seg_len));
                }
                rem -= seg_len;
            }
            Err(GeometryError::InvalidMeasurement("empty polyline".into()))
        }
        _ => Err(GeometryError::InvalidMeasurement(
            "divide/measure supports LINE, ARC, CIRCLE, LWPOLYLINE".into(),
        )),
    }
}

pub fn curve_length_2d(curve: &Curve2d) -> f64 {
    match curve {
        Curve2d::Line { start, end } => start.dist(*end),
        Curve2d::Circle { radius, .. } => TAU * radius,
        Curve2d::Arc {
            radius,
            start_angle_rad,
            end_angle_rad,
            ..
        } => radius * arc_sweep_ccw(*start_angle_rad, *end_angle_rad),
        Curve2d::LwPolyline { vertices, closed } => polyline_to_atomic_curves(vertices, *closed)
            .iter()
            .map(curve_length_2d)
            .sum(),
        Curve2d::Ellipse {
            center: _,
            major_axis,
            radius_ratio,
            start_angle_rad,
            end_angle_rad,
        } => ellipse_arc_length_2d(*major_axis, *radius_ratio, *start_angle_rad, *end_angle_rad),
        Curve2d::Spline {
            fit_points,
            control_points,
            closed,
        } => {
            let pts = if !fit_points.is_empty() {
                fit_points
            } else {
                control_points
            };
            if pts.len() < 2 {
                0.0
            } else {
                let mut sum: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
                if *closed && pts.len() >= 3 {
                    sum += pts.last().unwrap().dist(pts[0]);
                }
                sum
            }
        }
        _ => 0.0,
    }
}

/// Computes divide/measure points (`#23`) along a 2D curve.
pub fn compute_divide_or_measure_points_2d(
    curve: &Curve2d,
    equal_segments: Option<usize>,
    spacing: Option<f64>,
) -> Result<Vec<(Pt2, f64)>, GeometryError> {
    let total_len = curve_length_2d(curve);
    if total_len <= 1e-9 {
        return Err(GeometryError::InvalidMeasurement(
            "target curve has zero length".into(),
        ));
    }
    let is_closed = matches!(
        curve,
        Curve2d::Circle { .. } | Curve2d::LwPolyline { closed: true, .. }
    );
    let mut out = Vec::new();
    if let Some(n) = equal_segments {
        if n < 2 {
            return Err(GeometryError::InvalidMeasurement(
                "equal_segments must be >= 2".into(),
            ));
        }
        let step = total_len / (n as f64);
        let limit = if is_closed { n } else { n - 1 };
        for i in 1..=limit {
            let d = (i as f64) * step;
            out.push(curve_point_and_tangent_at_dist(curve, d)?);
        }
    } else if let Some(sp) = spacing {
        if !sp.is_finite() || sp <= 1e-9 {
            return Err(GeometryError::InvalidMeasurement(
                "spacing must be positive".into(),
            ));
        }
        let mut d = sp;
        let mut count = 0usize;
        while d < total_len - 1e-9 {
            if count >= 5000 {
                return Err(GeometryError::InvalidMeasurement(
                    "measure spacing produces > 5000 points".into(),
                ));
            }
            out.push(curve_point_and_tangent_at_dist(curve, d)?);
            d += sp;
            count += 1;
        }
    } else {
        return Err(GeometryError::InvalidMeasurement(
            "specify equal_segments or spacing".into(),
        ));
    }
    if out.is_empty() {
        return Err(GeometryError::InvalidMeasurement(
            "spacing exceeds curve length; zero markers placed".into(),
        ));
    }
    Ok(out)
}

/// Trims a 2D `LINE`, `ARC`, `CIRCLE`, or `LWPOLYLINE` at its intersections with `cutters` (`#31`).
pub fn trim_curve_2d(
    target: &Curve2d,
    cutters: &[Curve2d],
    pick_point: Pt2,
    tol: f64,
) -> Result<TrimResult2d, GeometryError> {
    match target {
        Curve2d::Line { start, end } => {
            let d = end.sub(*start);
            let len = d.norm();
            if len <= 1e-12 {
                return Err(GeometryError::DegenerateLineSegment {
                    length: len,
                    min_length: 1e-12,
                });
            }
            let u = d.scale(1.0 / len);
            let t_pick = (pick_point.sub(*start).dot(u) / len).clamp(0.0, 1.0);
            let mut ts = vec![0.0f64, 1.0f64];
            for cutter in cutters {
                for hit in compute_curve_intersections_2d(target, cutter, ExtendMode::None, tol)? {
                    let th = hit.point.sub(*start).dot(u) / len;
                    if th > 1e-6 && th < 1.0 - 1e-6 {
                        ts.push(th);
                    }
                }
            }
            ts.sort_by(|a, b| a.total_cmp(b));
            ts.dedup_by(|a, b| (*a - *b).abs() <= 1e-6);
            if ts.len() <= 2 {
                return Err(GeometryError::InvalidMeasurement(
                    "trim found no interior cutting intersection on LINE".into(),
                ));
            }
            let span_idx = (0..ts.len() - 1)
                .find(|&i| t_pick >= ts[i] - 1e-6 && t_pick <= ts[i + 1] + 1e-6)
                .unwrap_or(0);
            let t_left = ts[span_idx];
            let t_right = ts[span_idx + 1];
            let mut pieces = Vec::new();
            if t_left > 1e-6 {
                pieces.push(Curve2d::Line {
                    start: *start,
                    end: start.add(d.scale(t_left)),
                });
            }
            if t_right < 1.0 - 1e-6 {
                pieces.push(Curve2d::Line {
                    start: start.add(d.scale(t_right)),
                    end: *end,
                });
            }
            match pieces.len() {
                0 => Ok(TrimResult2d::Erased),
                1 => Ok(TrimResult2d::Modified(pieces.into_iter().next().unwrap())),
                _ => Ok(TrimResult2d::Split(pieces)),
            }
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
            let pick_ang =
                norm_angle_0_2pi((pick_point.y - center.y).atan2(pick_point.x - center.x));
            let t_pick = norm_angle_0_2pi(pick_ang - *start_angle_rad).min(sweep);
            let mut ts = vec![0.0f64, sweep];
            for cutter in cutters {
                for hit in compute_curve_intersections_2d(target, cutter, ExtendMode::None, tol)? {
                    let ha =
                        norm_angle_0_2pi((hit.point.y - center.y).atan2(hit.point.x - center.x));
                    let th = norm_angle_0_2pi(ha - *start_angle_rad);
                    if th > 1e-6 && th < sweep - 1e-6 {
                        ts.push(th);
                    }
                }
            }
            ts.sort_by(|a, b| a.total_cmp(b));
            ts.dedup_by(|a, b| (*a - *b).abs() <= 1e-6);
            if ts.len() <= 2 {
                return Err(GeometryError::InvalidMeasurement(
                    "trim found no interior cutting intersection on ARC".into(),
                ));
            }
            let span_idx = (0..ts.len() - 1)
                .find(|&i| t_pick >= ts[i] - 1e-6 && t_pick <= ts[i + 1] + 1e-6)
                .unwrap_or(0);
            let mut pieces = Vec::new();
            if ts[span_idx] > 1e-6 {
                pieces.push(Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: norm_angle_0_2pi(*start_angle_rad),
                    end_angle_rad: norm_angle_0_2pi(*start_angle_rad + ts[span_idx]),
                });
            }
            if ts[span_idx + 1] < sweep - 1e-6 {
                pieces.push(Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: norm_angle_0_2pi(*start_angle_rad + ts[span_idx + 1]),
                    end_angle_rad: norm_angle_0_2pi(*end_angle_rad),
                });
            }
            match pieces.len() {
                0 => Ok(TrimResult2d::Erased),
                1 => Ok(TrimResult2d::Modified(pieces.into_iter().next().unwrap())),
                _ => Ok(TrimResult2d::Split(pieces)),
            }
        }
        Curve2d::Circle { center, radius } => {
            let mut angs = Vec::new();
            for cutter in cutters {
                for hit in compute_curve_intersections_2d(target, cutter, ExtendMode::None, tol)? {
                    angs.push(norm_angle_0_2pi(
                        (hit.point.y - center.y).atan2(hit.point.x - center.x),
                    ));
                }
            }
            angs.sort_by(|a, b| a.total_cmp(b));
            angs.dedup_by(|a, b| (*a - *b).abs() <= 1e-6);
            if angs.len() < 2 {
                return Err(GeometryError::InvalidMeasurement(
                    "trim on CIRCLE requires at least 2 cutting intersections".into(),
                ));
            }
            let pa = norm_angle_0_2pi((pick_point.y - center.y).atan2(pick_point.x - center.x));
            let k = angs.len();
            let mut chosen_i = k - 1;
            for i in 0..k {
                let s = angs[i];
                let e = angs[(i + 1) % k];
                if angle_in_ccw_arc(pa, s, e, 1e-6) {
                    chosen_i = i;
                    break;
                }
            }
            let keep_start = angs[(chosen_i + 1) % k];
            let keep_end = angs[chosen_i];
            Ok(TrimResult2d::Modified(Curve2d::Arc {
                center: *center,
                radius: *radius,
                start_angle_rad: keep_start,
                end_angle_rad: keep_end,
            }))
        }
        Curve2d::LwPolyline { vertices, closed } => {
            // Pick closest straight/arc segment and trim that segment at interior intersection
            let mut segs = polyline_to_atomic_curves(vertices, *closed);
            if segs.is_empty() {
                return Err(GeometryError::InvalidMeasurement("empty polyline".into()));
            }
            // Only support end/segment trim on open polylines where pick falls on first or last segment for exact continuity
            if *closed {
                return Err(GeometryError::InvalidMeasurement("trim_curves on closed LWPOLYLINE is unsupported directly; explode or break first".into()));
            }
            let seg_idx = segs
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    let da = match a {
                        Curve2d::Line { start, end } => pick_point.dist(Pt2 {
                            x: 0.5 * (start.x + end.x),
                            y: 0.5 * (start.y + end.y),
                        }),
                        Curve2d::Arc { center, .. } => pick_point.dist(*center),
                        _ => f64::INFINITY,
                    };
                    let db = match b {
                        Curve2d::Line { start, end } => pick_point.dist(Pt2 {
                            x: 0.5 * (start.x + end.x),
                            y: 0.5 * (start.y + end.y),
                        }),
                        Curve2d::Arc { center, .. } => pick_point.dist(*center),
                        _ => f64::INFINITY,
                    };
                    da.total_cmp(&db)
                })
                .map(|(i, _)| i)
                .unwrap_or(0);
            if seg_idx == 0 {
                if let Curve2d::Line { start: _, end } = segs[0] {
                    if let TrimResult2d::Modified(Curve2d::Line { start: ns, end: ne }) =
                        trim_curve_2d(&segs[0], cutters, pick_point, tol)?
                    {
                        if ne.dist(end) <= tol {
                            let mut new_verts = vertices.clone();
                            new_verts[0].x = ns.x;
                            new_verts[0].y = ns.y;
                            return Ok(TrimResult2d::Modified(Curve2d::LwPolyline {
                                vertices: new_verts,
                                closed: false,
                            }));
                        }
                    }
                }
            } else if seg_idx + 1 == segs.len() {
                if let Curve2d::Line { start, .. } = segs[seg_idx] {
                    if let TrimResult2d::Modified(Curve2d::Line { start: ns, end: ne }) =
                        trim_curve_2d(&segs[seg_idx], cutters, pick_point, tol)?
                    {
                        if ns.dist(start) <= tol {
                            let mut new_verts = vertices.clone();
                            let last = new_verts.last_mut().unwrap();
                            last.x = ne.x;
                            last.y = ne.y;
                            return Ok(TrimResult2d::Modified(Curve2d::LwPolyline {
                                vertices: new_verts,
                                closed: false,
                            }));
                        }
                    }
                }
            }
            segs.clear();
            Err(GeometryError::InvalidMeasurement(
                "polyline trim supported on boundary end segments cleanly".into(),
            ))
        }
        _ => Err(GeometryError::InvalidMeasurement(
            "trim unsupported for this curve type".into(),
        )),
    }
}

/// Extends an open 2D `LINE`, `ARC`, or open `LWPOLYLINE` to the nearest boundary edge (`#32`).
pub fn extend_curve_2d(
    target: &Curve2d,
    boundaries: &[Curve2d],
    selector: EndSelector,
    pick_point: Option<Pt2>,
    tol: f64,
) -> Result<Curve2d, GeometryError> {
    match target {
        Curve2d::Line { start, end } => {
            let d = end.sub(*start);
            let len = d.norm();
            if len <= 1e-12 {
                return Err(GeometryError::DegenerateLineSegment {
                    length: len,
                    min_length: 1e-12,
                });
            }
            let extend_start = match selector {
                EndSelector::Start => true,
                EndSelector::End => false,
                EndSelector::NearestToPick => pick_point
                    .map(|p| p.dist(*start) < p.dist(*end))
                    .unwrap_or(false),
            };
            let (origin, dir) = if extend_start {
                (*start, start.sub(*end).scale(1.0 / len))
            } else {
                (*end, d.scale(1.0 / len))
            };
            let probe_ray = Curve2d::Ray { base: origin, dir };
            let mut best_dist = f64::INFINITY;
            let mut best_pt = None;
            for b in boundaries {
                for hit in compute_curve_intersections_2d(&probe_ray, b, ExtendMode::None, tol)? {
                    let dist_along = hit.point.sub(origin).dot(dir);
                    if dist_along > tol.max(1e-5) && dist_along < best_dist {
                        best_dist = dist_along;
                        best_pt = Some(hit.point);
                    }
                }
            }
            let Some(new_pt) = best_pt else {
                return Err(GeometryError::InvalidMeasurement(
                    "extend found no boundary intersection ahead of selected endpoint".into(),
                ));
            };
            Ok(if extend_start {
                Curve2d::Line {
                    start: new_pt,
                    end: *end,
                }
            } else {
                Curve2d::Line {
                    start: *start,
                    end: new_pt,
                }
            })
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            let p0 = Pt2 {
                x: center.x + radius * start_angle_rad.cos(),
                y: center.y + radius * start_angle_rad.sin(),
            };
            let p1 = Pt2 {
                x: center.x + radius * end_angle_rad.cos(),
                y: center.y + radius * end_angle_rad.sin(),
            };
            let extend_start = match selector {
                EndSelector::Start => true,
                EndSelector::End => false,
                EndSelector::NearestToPick => {
                    pick_point.map(|p| p.dist(p0) < p.dist(p1)).unwrap_or(false)
                }
            };
            let full = Curve2d::Circle {
                center: *center,
                radius: *radius,
            };
            let mut candidates = Vec::new();
            for b in boundaries {
                for hit in compute_curve_intersections_2d(&full, b, ExtendMode::None, tol)? {
                    let ang =
                        norm_angle_0_2pi((hit.point.y - center.y).atan2(hit.point.x - center.x));
                    if !angle_in_ccw_arc(ang, *start_angle_rad, *end_angle_rad, 1e-6) {
                        let dist_ang = if extend_start {
                            norm_angle_0_2pi(*start_angle_rad - ang)
                        } else {
                            norm_angle_0_2pi(ang - *end_angle_rad)
                        };
                        if dist_ang > 1e-6 {
                            candidates.push((dist_ang, ang));
                        }
                    }
                }
            }
            let Some((_, best_ang)) = candidates.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))
            else {
                return Err(GeometryError::InvalidMeasurement(
                    "extend found no boundary intersection along ARC circle".into(),
                ));
            };
            Ok(if extend_start {
                Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: best_ang,
                    end_angle_rad: *end_angle_rad,
                }
            } else {
                Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: *start_angle_rad,
                    end_angle_rad: best_ang,
                }
            })
        }
        Curve2d::LwPolyline { vertices, closed } if !*closed && vertices.len() >= 2 => {
            let n = vertices.len();
            let p_start = Pt2 {
                x: vertices[0].x,
                y: vertices[0].y,
            };
            let p_end = Pt2 {
                x: vertices[n - 1].x,
                y: vertices[n - 1].y,
            };
            let extend_start = match selector {
                EndSelector::Start => true,
                EndSelector::End => false,
                EndSelector::NearestToPick => pick_point
                    .map(|p| p.dist(p_start) < p.dist(p_end))
                    .unwrap_or(false),
            };
            let seg = if extend_start {
                Curve2d::Line {
                    start: p_start,
                    end: Pt2 {
                        x: vertices[1].x,
                        y: vertices[1].y,
                    },
                }
            } else {
                Curve2d::Line {
                    start: Pt2 {
                        x: vertices[n - 2].x,
                        y: vertices[n - 2].y,
                    },
                    end: p_end,
                }
            };
            let ext_seg = extend_curve_2d(
                &seg,
                boundaries,
                if extend_start {
                    EndSelector::Start
                } else {
                    EndSelector::End
                },
                None,
                tol,
            )?;
            let mut out = vertices.clone();
            if let Curve2d::Line { start, end } = ext_seg {
                if extend_start {
                    out[0].x = start.x;
                    out[0].y = start.y;
                } else {
                    out[n - 1].x = end.x;
                    out[n - 1].y = end.y;
                }
            }
            Ok(Curve2d::LwPolyline {
                vertices: out,
                closed: false,
            })
        }
        _ => Err(GeometryError::InvalidMeasurement(
            "extend requires open LINE, ARC, or open LWPOLYLINE".into(),
        )),
    }
}

fn pick_corner_ray_unit(a: Pt2, b: Pt2, corner: Pt2, pick: Option<Pt2>) -> Pt2 {
    let d = b.sub(a);
    let len = d.norm().max(1e-12);
    let u = d.scale(1.0 / len);
    if let Some(pk) = pick {
        let proj = pk.sub(corner).dot(u);
        if proj.abs() > 1e-9 {
            return if proj > 0.0 { u } else { u.scale(-1.0) };
        }
    }
    let pa = a.sub(corner).dot(u);
    let pb = b.sub(corner).dot(u);
    if pa.abs() >= pb.abs() {
        if pa >= 0.0 {
            u
        } else {
            u.scale(-1.0)
        }
    } else if pb >= 0.0 {
        u
    } else {
        u.scale(-1.0)
    }
}

fn kept_far_endpoint(a: Pt2, b: Pt2, corner: Pt2, u_kept: Pt2) -> Pt2 {
    let pa = a.sub(corner).dot(u_kept);
    let pb = b.sub(corner).dot(u_kept);
    if pa >= pb {
        a
    } else {
        b
    }
}

/// Computes a tangent circular fillet (`radius >= 0`) between two non-parallel 2D lines (`#33`).
#[allow(clippy::too_many_arguments)]
pub fn fillet_lines_2d(
    l1_start: Pt2,
    l1_end: Pt2,
    l2_start: Pt2,
    l2_end: Pt2,
    radius: f64,
    trim_inputs: bool,
    pick1: Option<Pt2>,
    pick2: Option<Pt2>,
    tol: f64,
) -> Result<FilletOutput2d, GeometryError> {
    if !radius.is_finite() || radius < 0.0 {
        return Err(GeometryError::InvalidRadius {
            radius,
            reason: "fillet radius must be >= 0".into(),
        });
    }
    let d1 = l1_end.sub(l1_start);
    let d2 = l2_end.sub(l2_start);
    let len1 = d1.norm();
    let len2 = d2.norm();
    if len1 <= 1e-12 || len2 <= 1e-12 {
        return Err(GeometryError::DegenerateLineSegment {
            length: len1.min(len2),
            min_length: 1e-12,
        });
    }
    let denom = d1.cross(d2);
    if denom.abs() <= 1e-10 * len1 * len2 {
        return Err(GeometryError::InvalidMeasurement(
            "cannot fillet parallel or collinear lines".into(),
        ));
    }
    let t = l2_start.sub(l1_start).cross(d2) / denom;
    let p_int = l1_start.add(d1.scale(t));

    let u1 = pick_corner_ray_unit(l1_start, l1_end, p_int, pick1);
    let u2 = pick_corner_ray_unit(l2_start, l2_end, p_int, pick2);
    let cos_alpha = u1.dot(u2).clamp(-0.9999999999, 0.9999999999);
    let alpha = cos_alpha.acos();

    let setback = if radius <= tol {
        0.0
    } else {
        radius / (0.5 * alpha).tan()
    };
    let t1 = p_int.add(u1.scale(setback));
    let t2 = p_int.add(u2.scale(setback));

    let far1 = kept_far_endpoint(l1_start, l1_end, p_int, u1);
    let far2 = kept_far_endpoint(l2_start, l2_end, p_int, u2);
    let (first_trimmed, second_trimmed) = if trim_inputs {
        let trim1 = if far1.dist(t1) > 1e-6 {
            Some(if l1_start.dist(far1) <= l1_end.dist(far1) {
                (far1, t1)
            } else {
                (t1, far1)
            })
        } else {
            None
        };
        let trim2 = if far2.dist(t2) > 1e-6 {
            Some(if l2_start.dist(far2) <= l2_end.dist(far2) {
                (far2, t2)
            } else {
                (t2, far2)
            })
        } else {
            None
        };
        (trim1, trim2)
    } else {
        (None, None)
    };

    let fillet_arc = if radius > tol {
        let bis = u1.add(u2);
        let bis_norm = bis.norm();
        if bis_norm <= 1e-12 {
            return Err(GeometryError::InvalidMeasurement(
                "degenerate fillet angle bisector".into(),
            ));
        }
        let b_unit = bis.scale(1.0 / bis_norm);
        let c_dist = radius / (0.5 * alpha).sin();
        let center = p_int.add(b_unit.scale(c_dist));
        let a1 = norm_angle_0_2pi((t1.y - center.y).atan2(t1.x - center.x));
        let a2 = norm_angle_0_2pi((t2.y - center.y).atan2(t2.x - center.x));
        let ccw_12 = norm_angle_0_2pi(a2 - a1);
        let (sa, ea) = if ccw_12 <= PI { (a1, a2) } else { (a2, a1) };
        Some(Curve2d::Arc {
            center,
            radius,
            start_angle_rad: sa,
            end_angle_rad: ea,
        })
    } else {
        None
    };

    Ok(FilletOutput2d {
        intersection_point: p_int,
        first_trimmed,
        second_trimmed,
        fillet_arc,
    })
}

/// Computes a straight chamfer (`dist1 >= 0`, `dist2 >= 0`) between two non-parallel 2D lines (`#34`).
#[allow(clippy::too_many_arguments)]
pub fn chamfer_lines_2d(
    l1_start: Pt2,
    l1_end: Pt2,
    l2_start: Pt2,
    l2_end: Pt2,
    dist1: f64,
    dist2: f64,
    trim_inputs: bool,
    pick1: Option<Pt2>,
    pick2: Option<Pt2>,
) -> Result<ChamferOutput2d, GeometryError> {
    if !dist1.is_finite() || !dist2.is_finite() || dist1 < 0.0 || dist2 < 0.0 {
        return Err(GeometryError::InvalidMeasurement(
            "chamfer distances must be finite and >= 0".into(),
        ));
    }
    let d1 = l1_end.sub(l1_start);
    let d2 = l2_end.sub(l2_start);
    let len1 = d1.norm();
    let len2 = d2.norm();
    if len1 <= 1e-12 || len2 <= 1e-12 {
        return Err(GeometryError::DegenerateLineSegment {
            length: len1.min(len2),
            min_length: 1e-12,
        });
    }
    let denom = d1.cross(d2);
    if denom.abs() <= 1e-10 * len1 * len2 {
        return Err(GeometryError::InvalidMeasurement(
            "cannot chamfer parallel lines".into(),
        ));
    }
    let t = l2_start.sub(l1_start).cross(d2) / denom;
    let p_int = l1_start.add(d1.scale(t));

    let u1 = pick_corner_ray_unit(l1_start, l1_end, p_int, pick1);
    let u2 = pick_corner_ray_unit(l2_start, l2_end, p_int, pick2);
    let c1 = p_int.add(u1.scale(dist1));
    let c2 = p_int.add(u2.scale(dist2));
    if c1.dist(c2) <= 1e-9 && (dist1 > 1e-9 || dist2 > 1e-9) {
        return Err(GeometryError::InvalidMeasurement(
            "chamfer points coincide".into(),
        ));
    }
    let far1 = kept_far_endpoint(l1_start, l1_end, p_int, u1);
    let far2 = kept_far_endpoint(l2_start, l2_end, p_int, u2);
    let (first_trimmed, second_trimmed) = if trim_inputs {
        let t1 = Some(if l1_start.dist(far1) <= l1_end.dist(far1) {
            (far1, c1)
        } else {
            (c1, far1)
        });
        let t2 = Some(if l2_start.dist(far2) <= l2_end.dist(far2) {
            (far2, c2)
        } else {
            (c2, far2)
        });
        (t1, t2)
    } else {
        (None, None)
    };
    Ok(ChamferOutput2d {
        intersection_point: p_int,
        first_trimmed,
        second_trimmed,
        chamfer_line: (c1, c2),
    })
}

/// Fillets every interior corner of a straight-segment `LWPOLYLINE` (`#33`).
pub fn fillet_polyline_2d(
    vertices: &[Vertex2d],
    closed: bool,
    radius: f64,
    tol: f64,
) -> Result<Vec<Vertex2d>, GeometryError> {
    if vertices.len() < 3 {
        return Err(GeometryError::InvalidMeasurement(
            "polyline fillet requires at least 3 vertices".into(),
        ));
    }
    if radius <= tol {
        return Ok(vertices.to_vec());
    }
    let n = vertices.len();
    let mut out = Vec::new();
    if !closed {
        out.push(vertices[0]);
    }
    let corner_range = if closed { 0..n } else { 1..(n - 1) };
    for i in corner_range {
        let p_prev = vertices[(i + n - 1) % n];
        let p_curr = vertices[i];
        let p_next = vertices[(i + 1) % n];
        let res = fillet_lines_2d(
            Pt2 {
                x: p_prev.x,
                y: p_prev.y,
            },
            Pt2 {
                x: p_curr.x,
                y: p_curr.y,
            },
            Pt2 {
                x: p_curr.x,
                y: p_curr.y,
            },
            Pt2 {
                x: p_next.x,
                y: p_next.y,
            },
            radius,
            true,
            None,
            None,
            tol,
        )?;
        let t1 = res.first_trimmed.map(|(_, e)| e).unwrap_or(Pt2 {
            x: p_curr.x,
            y: p_curr.y,
        });
        let t2 = res.second_trimmed.map(|(s, _)| s).unwrap_or(Pt2 {
            x: p_curr.x,
            y: p_curr.y,
        });
        let v_prev_to_curr = Pt2 {
            x: p_curr.x - p_prev.x,
            y: p_curr.y - p_prev.y,
        };
        let v_curr_to_next = Pt2 {
            x: p_next.x - p_curr.x,
            y: p_next.y - p_curr.y,
        };
        let cross_turn = v_prev_to_curr.cross(v_curr_to_next);
        let bulge_abs = if let Some(Curve2d::Arc {
            start_angle_rad,
            end_angle_rad,
            ..
        }) = res.fillet_arc
        {
            (0.25 * arc_sweep_ccw(start_angle_rad, end_angle_rad)).tan()
        } else {
            0.0
        };
        let bulge = if cross_turn >= 0.0 {
            bulge_abs
        } else {
            -bulge_abs
        };
        out.push(Vertex2d {
            x: t1.x,
            y: t1.y,
            bulge,
        });
        out.push(Vertex2d {
            x: t2.x,
            y: t2.y,
            bulge: 0.0,
        });
    }
    if !closed {
        out.push(vertices[n - 1]);
    }
    Ok(out)
}

/// Joins endpoint-contiguous `LINE`, `ARC`, and open `LWPOLYLINE` curves into a continuous `LWPOLYLINE` (`#35`).
pub fn join_curves_to_polyline_2d(
    curves: &[Curve2d],
    fuzz_tol: f64,
) -> Result<(Vec<Vertex2d>, bool), GeometryError> {
    if curves.is_empty() {
        return Err(GeometryError::InvalidMeasurement(
            "join_curves requires at least 1 curve".into(),
        ));
    }
    let mut directed: Vec<Vec<Vertex2d>> = Vec::new();
    for c in curves {
        match c {
            Curve2d::Line { start, end } => {
                directed.push(vec![
                    Vertex2d {
                        x: start.x,
                        y: start.y,
                        bulge: 0.0,
                    },
                    Vertex2d {
                        x: end.x,
                        y: end.y,
                        bulge: 0.0,
                    },
                ]);
            }
            Curve2d::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
            } => {
                let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
                let bulge = (0.25 * sweep).tan();
                let p0 = Pt2 {
                    x: center.x + radius * start_angle_rad.cos(),
                    y: center.y + radius * start_angle_rad.sin(),
                };
                let p1 = Pt2 {
                    x: center.x + radius * end_angle_rad.cos(),
                    y: center.y + radius * end_angle_rad.sin(),
                };
                directed.push(vec![
                    Vertex2d {
                        x: p0.x,
                        y: p0.y,
                        bulge,
                    },
                    Vertex2d {
                        x: p1.x,
                        y: p1.y,
                        bulge: 0.0,
                    },
                ]);
            }
            Curve2d::LwPolyline { vertices, closed } => {
                if *closed {
                    if curves.len() == 1 {
                        return Ok((vertices.clone(), true));
                    }
                    return Err(GeometryError::InvalidMeasurement(
                        "cannot join closed polyline with other curves".into(),
                    ));
                }
                if vertices.len() >= 2 {
                    directed.push(vertices.clone());
                }
            }
            _ => {
                return Err(GeometryError::InvalidMeasurement(
                    "join_curves supports LINE, ARC, and open LWPOLYLINE".into(),
                ));
            }
        }
    }
    if directed.is_empty() {
        return Err(GeometryError::InvalidMeasurement(
            "no joinable segments".into(),
        ));
    }
    let mut chain = directed.remove(0);
    let mut progress = true;
    while !directed.is_empty() && progress {
        progress = false;
        let head = Pt2 {
            x: chain[0].x,
            y: chain[0].y,
        };
        let tail = Pt2 {
            x: chain.last().unwrap().x,
            y: chain.last().unwrap().y,
        };
        for idx in 0..directed.len() {
            let cand = &directed[idx];
            let cs = Pt2 {
                x: cand[0].x,
                y: cand[0].y,
            };
            let ce = Pt2 {
                x: cand.last().unwrap().x,
                y: cand.last().unwrap().y,
            };
            if tail.dist(cs) <= fuzz_tol {
                let piece = directed.remove(idx);
                if let Some(last) = chain.last_mut() {
                    last.bulge = piece[0].bulge;
                }
                chain.extend_from_slice(&piece[1..]);
                progress = true;
                break;
            } else if tail.dist(ce) <= fuzz_tol {
                let piece = reverse_polyline_vertices(&directed.remove(idx));
                if let Some(last) = chain.last_mut() {
                    last.bulge = piece[0].bulge;
                }
                chain.extend_from_slice(&piece[1..]);
                progress = true;
                break;
            } else if head.dist(ce) <= fuzz_tol {
                let mut piece = directed.remove(idx);
                if let Some(last) = piece.last_mut() {
                    last.bulge = chain[0].bulge;
                }
                piece.extend_from_slice(&chain[1..]);
                chain = piece;
                progress = true;
                break;
            } else if head.dist(cs) <= fuzz_tol {
                let mut piece = reverse_polyline_vertices(&directed.remove(idx));
                if let Some(last) = piece.last_mut() {
                    last.bulge = chain[0].bulge;
                }
                piece.extend_from_slice(&chain[1..]);
                chain = piece;
                progress = true;
                break;
            }
        }
    }
    if !directed.is_empty() {
        return Err(GeometryError::InvalidMeasurement(format!(
            "join_curves could not connect {} curve(s) within fuzz_tolerance={fuzz_tol}",
            directed.len()
        )));
    }
    let first = Pt2 {
        x: chain[0].x,
        y: chain[0].y,
    };
    let last = Pt2 {
        x: chain.last().unwrap().x,
        y: chain.last().unwrap().y,
    };
    let closed = if chain.len() >= 3 && first.dist(last) <= fuzz_tol {
        chain.pop();
        true
    } else {
        false
    };
    Ok((chain, closed))
}

/// Breaks or splits a 2D `LINE`, `ARC`, `CIRCLE`, or `LWPOLYLINE` at `p1` (or `[p1, p2]`) (`#36`).
pub fn break_curve_2d(
    target: &Curve2d,
    p1: Pt2,
    p2: Option<Pt2>,
    tol: f64,
) -> Result<Vec<Curve2d>, GeometryError> {
    let p2_eff = p2.unwrap_or(p1);
    let single_point = p1.dist(p2_eff) <= tol.max(1e-6);
    match target {
        Curve2d::Line { start, end } => {
            let d = end.sub(*start);
            let len = d.norm();
            if len <= 1e-12 {
                return Err(GeometryError::DegenerateLineSegment {
                    length: len,
                    min_length: 1e-12,
                });
            }
            let u = d.scale(1.0 / len);
            let t1 = (p1.sub(*start).dot(u) / len).clamp(0.0, 1.0);
            let t2 = (p2_eff.sub(*start).dot(u) / len).clamp(0.0, 1.0);
            let (tmin, tmax) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
            if single_point {
                if tmin <= 1e-6 || tmin >= 1.0 - 1e-6 {
                    return Err(GeometryError::InvalidMeasurement(
                        "split point must lie strictly inside LINE".into(),
                    ));
                }
                let mid = start.add(d.scale(tmin));
                return Ok(vec![
                    Curve2d::Line {
                        start: *start,
                        end: mid,
                    },
                    Curve2d::Line {
                        start: mid,
                        end: *end,
                    },
                ]);
            }
            let mut out = Vec::new();
            if tmin > 1e-6 {
                out.push(Curve2d::Line {
                    start: *start,
                    end: start.add(d.scale(tmin)),
                });
            }
            if tmax < 1.0 - 1e-6 {
                out.push(Curve2d::Line {
                    start: start.add(d.scale(tmax)),
                    end: *end,
                });
            }
            if out.is_empty() {
                return Err(GeometryError::InvalidMeasurement(
                    "break interval removes entire LINE".into(),
                ));
            }
            Ok(out)
        }
        Curve2d::Circle { center, radius } => {
            if single_point {
                return Err(GeometryError::InvalidMeasurement(
                    "breaking closed CIRCLE requires two distinct break points".into(),
                ));
            }
            let a1 = norm_angle_0_2pi((p1.y - center.y).atan2(p1.x - center.x));
            let a2 = norm_angle_0_2pi((p2_eff.y - center.y).atan2(p2_eff.x - center.x));
            if (a1 - a2).abs() <= 1e-6 {
                return Err(GeometryError::InvalidMeasurement(
                    "circle break angles are indistinguishable".into(),
                ));
            }
            Ok(vec![Curve2d::Arc {
                center: *center,
                radius: *radius,
                start_angle_rad: a2,
                end_angle_rad: a1,
            }])
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
            let a1 = norm_angle_0_2pi((p1.y - center.y).atan2(p1.x - center.x));
            let a2 = norm_angle_0_2pi((p2_eff.y - center.y).atan2(p2_eff.x - center.x));
            let t1 = norm_angle_0_2pi(a1 - *start_angle_rad).min(sweep);
            let t2 = norm_angle_0_2pi(a2 - *start_angle_rad).min(sweep);
            let (tmin, tmax) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
            if single_point {
                if tmin <= 1e-6 || tmin >= sweep - 1e-6 {
                    return Err(GeometryError::InvalidMeasurement(
                        "split point must lie strictly inside ARC".into(),
                    ));
                }
                let mid_ang = norm_angle_0_2pi(*start_angle_rad + tmin);
                return Ok(vec![
                    Curve2d::Arc {
                        center: *center,
                        radius: *radius,
                        start_angle_rad: *start_angle_rad,
                        end_angle_rad: mid_ang,
                    },
                    Curve2d::Arc {
                        center: *center,
                        radius: *radius,
                        start_angle_rad: mid_ang,
                        end_angle_rad: *end_angle_rad,
                    },
                ]);
            }
            let mut out = Vec::new();
            if tmin > 1e-6 {
                out.push(Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: *start_angle_rad,
                    end_angle_rad: norm_angle_0_2pi(*start_angle_rad + tmin),
                });
            }
            if tmax < sweep - 1e-6 {
                out.push(Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: norm_angle_0_2pi(*start_angle_rad + tmax),
                    end_angle_rad: *end_angle_rad,
                });
            }
            if out.is_empty() {
                return Err(GeometryError::InvalidMeasurement(
                    "break interval removes entire ARC".into(),
                ));
            }
            Ok(out)
        }
        Curve2d::LwPolyline { vertices, closed } if !*closed && vertices.len() >= 2 => {
            if !single_point {
                return Err(GeometryError::InvalidMeasurement("2-point break on LWPOLYLINE is unsupported directly; use single-point split or explode".into()));
            }
            let segs = polyline_to_atomic_curves(vertices, false);
            let mut best_seg = 0usize;
            let mut best_d = f64::INFINITY;
            for (i, seg) in segs.iter().enumerate() {
                if let Curve2d::Line { start, end } = seg {
                    let d = end.sub(*start);
                    let len = d.norm();
                    if len > 1e-12 {
                        let t = (p1.sub(*start).dot(d) / (len * len)).clamp(0.0, 1.0);
                        let dist = p1.dist(start.add(d.scale(t)));
                        if dist < best_d {
                            best_d = dist;
                            best_seg = i;
                        }
                    }
                }
            }
            let break_pt = match segs[best_seg] {
                Curve2d::Line { start, end } => {
                    let d = end.sub(start);
                    let len_sq = d.dot(d);
                    let t = (p1.sub(start).dot(d) / len_sq).clamp(0.0, 1.0);
                    start.add(d.scale(t))
                }
                _ => p1,
            };
            let mut left = vertices[..=best_seg].to_vec();
            if left
                .last()
                .map(|v| Pt2 { x: v.x, y: v.y }.dist(break_pt) > 1e-6)
                .unwrap_or(false)
            {
                left.last_mut().unwrap().bulge = 0.0;
                left.push(Vertex2d {
                    x: break_pt.x,
                    y: break_pt.y,
                    bulge: 0.0,
                });
            }
            let mut right = vec![Vertex2d {
                x: break_pt.x,
                y: break_pt.y,
                bulge: 0.0,
            }];
            if best_seg + 1 < vertices.len() {
                let first_after = Pt2 {
                    x: vertices[best_seg + 1].x,
                    y: vertices[best_seg + 1].y,
                };
                if first_after.dist(break_pt) <= 1e-6 {
                    right = vertices[(best_seg + 1)..].to_vec();
                } else {
                    right.extend_from_slice(&vertices[(best_seg + 1)..]);
                }
            }
            if left.len() < 2 || right.len() < 2 {
                return Err(GeometryError::InvalidMeasurement(
                    "split point coincides with polyline endpoint".into(),
                ));
            }
            Ok(vec![
                Curve2d::LwPolyline {
                    vertices: left,
                    closed: false,
                },
                Curve2d::LwPolyline {
                    vertices: right,
                    closed: false,
                },
            ])
        }
        _ => Err(GeometryError::InvalidMeasurement(
            "break_or_split supports LINE, ARC, CIRCLE, and open LWPOLYLINE".into(),
        )),
    }
}

pub fn reverse_polyline_vertices(vertices: &[Vertex2d]) -> Vec<Vertex2d> {
    let n = vertices.len();
    let mut rev = Vec::with_capacity(n);
    for i in (0..n).rev() {
        let bulge = if i > 0 { -vertices[i - 1].bulge } else { 0.0 };
        rev.push(Vertex2d {
            x: vertices[i].x,
            y: vertices[i].y,
            bulge,
        });
    }
    rev
}

fn perp_dist(p: Pt2, a: Pt2, b: Pt2) -> f64 {
    let d = b.sub(a);
    let len = d.norm();
    if len <= 1e-12 {
        p.dist(a)
    } else {
        (d.cross(p.sub(a)) / len).abs()
    }
}

fn rdp_range(pts: &[Vertex2d], eps: f64, keep: &mut [bool], lo: usize, hi: usize) {
    if hi <= lo + 1 {
        return;
    }
    let a = Pt2 {
        x: pts[lo].x,
        y: pts[lo].y,
    };
    let b = Pt2 {
        x: pts[hi].x,
        y: pts[hi].y,
    };
    let mut max_d = -1.0;
    let mut best = lo;
    for (i, pt) in pts.iter().enumerate().take(hi).skip(lo + 1) {
        let d = perp_dist(Pt2 { x: pt.x, y: pt.y }, a, b);
        if d > max_d {
            max_d = d;
            best = i;
        }
    }
    if max_d > eps {
        keep[best] = true;
        rdp_range(pts, eps, keep, lo, best);
        rdp_range(pts, eps, keep, best, hi);
    }
}

/// Simplifies straight-segment polylines via Ramer-Douglas-Peucker (`#38`), rejecting bulged arcs cleanly.
pub fn simplify_polyline_rdp(
    vertices: &[Vertex2d],
    closed: bool,
    tolerance: f64,
) -> Result<Vec<Vertex2d>, GeometryError> {
    if !tolerance.is_finite() || tolerance <= 0.0 {
        return Err(GeometryError::InvalidMeasurement(
            "simplify_tolerance must be finite and > 0".into(),
        ));
    }
    if vertices.iter().any(|v| v.bulge.abs() > 1e-9) {
        return Err(GeometryError::InvalidMeasurement(
            "simplify supports straight-segment LWPOLYLINE only".into(),
        ));
    }
    if vertices.len() <= 2 {
        return Ok(vertices.to_vec());
    }
    let mut keep = vec![false; vertices.len()];
    keep[0] = true;
    keep[vertices.len() - 1] = true;
    rdp_range(vertices, tolerance, &mut keep, 0, vertices.len() - 1);
    let simplified: Vec<Vertex2d> = vertices
        .iter()
        .enumerate()
        .filter(|(i, _)| keep[*i])
        .map(|(_, v)| *v)
        .collect();
    if closed && simplified.len() < 3 {
        return Ok(vertices.to_vec());
    }
    Ok(simplified)
}

pub fn compute_rectangular_array_transforms(
    rows: usize,
    columns: usize,
    row_spacing: f64,
    column_spacing: f64,
    grid_angle_deg: f64,
) -> Result<Vec<(f64, f64)>, GeometryError> {
    if rows == 0 || columns == 0 || rows * columns < 2 || rows * columns > 5000 {
        return Err(GeometryError::InvalidMeasurement(
            "rectangular array requires 2 <= rows * columns <= 5000".into(),
        ));
    }
    if !row_spacing.is_finite() || !column_spacing.is_finite() || !grid_angle_deg.is_finite() {
        return Err(GeometryError::InvalidMeasurement(
            "array spacing and angle must be finite".into(),
        ));
    }
    let (s, c) = grid_angle_deg.to_radians().sin_cos();
    let mut deltas = Vec::with_capacity(rows * columns - 1);
    for r in 0..rows {
        for col in 0..columns {
            if r == 0 && col == 0 {
                continue;
            }
            let lx = (col as f64) * column_spacing;
            let ly = (r as f64) * row_spacing;
            deltas.push((lx * c - ly * s, lx * s + ly * c));
        }
    }
    Ok(deltas)
}

pub fn compute_polar_array_transforms(
    center: Pt2,
    item_count: usize,
    fill_angle_deg: f64,
    rotate_items: bool,
) -> Result<Vec<Transform2d>, GeometryError> {
    if !(2..=5000).contains(&item_count) || !fill_angle_deg.is_finite() {
        return Err(GeometryError::InvalidMeasurement(
            "polar array requires 2 <= item_count <= 5000".into(),
        ));
    }
    let full = (fill_angle_deg.abs() - 360.0).abs() <= 1e-6;
    let step = if full {
        fill_angle_deg / (item_count as f64)
    } else {
        fill_angle_deg / ((item_count - 1) as f64)
    };
    let mut out = Vec::with_capacity(item_count - 1);
    for i in 1..item_count {
        let ang_deg = (i as f64) * step;
        out.push(Transform2d {
            translation_x: 0.0,
            translation_y: 0.0,
            rotation_center_x: center.x,
            rotation_center_y: center.y,
            rotation_deg: if rotate_items { ang_deg } else { 0.0 },
        });
    }
    Ok(out)
}

/// Entity input record for topology audit & overkill (`#40`, `#82`).
#[derive(Debug, Clone)]
pub struct TopologyAuditEntity {
    pub handle: String,
    pub layer: String,
    pub entity_type: String,
    pub curve: Option<Curve2d>,
    pub bbox: Option<(Pt2, Pt2)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyDuplicateFinding {
    pub handle_a: String,
    pub handle_b: String,
    pub entity_type: String,
    pub layer: String,
    pub overlap_length: Option<f64>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyNearGapFinding {
    pub handle_a: String,
    pub handle_b: String,
    pub point_a: Pt2,
    pub point_b: Pt2,
    pub gap_distance: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyOvershootFinding {
    pub handle: String,
    pub cutting_handle: String,
    pub free_endpoint: Pt2,
    pub intersection_point: Pt2,
    pub tail_length: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyCollisionFinding {
    pub handle_a: String,
    pub handle_b: String,
    pub type_a: String,
    pub type_b: String,
    pub overlap_min: Pt2,
    pub overlap_max: Pt2,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyCollinearMergePlan {
    pub erase_handles: Vec<String>,
    pub replacement_layer: String,
    pub replacement_start: Pt2,
    pub replacement_end: Pt2,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyAuditReport2d {
    pub evaluated_count: usize,
    pub skipped_count: usize,
    pub duplicate_pairs: Vec<TopologyDuplicateFinding>,
    pub collinear_overlap_pairs: Vec<TopologyDuplicateFinding>,
    pub duplicate_erase_handles: Vec<String>,
    pub collinear_merge_plans: Vec<TopologyCollinearMergePlan>,
    pub near_gap_pairs: Vec<TopologyNearGapFinding>,
    pub dangling_overshoots: Vec<TopologyOvershootFinding>,
    pub annotation_collisions: Vec<TopologyCollisionFinding>,
}

fn canonical_curve_key_match(a: &Curve2d, b: &Curve2d, tol: f64) -> bool {
    match (a, b) {
        (
            Curve2d::Line {
                start: as0,
                end: ae0,
            },
            Curve2d::Line {
                start: bs0,
                end: be0,
            },
        ) => {
            (as0.dist(*bs0) <= tol && ae0.dist(*be0) <= tol)
                || (as0.dist(*be0) <= tol && ae0.dist(*bs0) <= tol)
        }
        (
            Curve2d::Circle {
                center: ac,
                radius: ar,
            },
            Curve2d::Circle {
                center: bc,
                radius: br,
            },
        ) => ac.dist(*bc) <= tol && (ar - br).abs() <= tol,
        (
            Curve2d::Arc {
                center: ac,
                radius: ar,
                start_angle_rad: asa,
                end_angle_rad: aea,
            },
            Curve2d::Arc {
                center: bc,
                radius: br,
                start_angle_rad: bsa,
                end_angle_rad: bea,
            },
        ) => {
            let tol_rad = tol / ar.max(1.0);
            ac.dist(*bc) <= tol
                && (ar - br).abs() <= tol
                && (norm_angle_0_2pi(*asa - *bsa).min(TAU - norm_angle_0_2pi(*asa - *bsa)))
                    <= tol_rad
                && (norm_angle_0_2pi(*aea - *bea).min(TAU - norm_angle_0_2pi(*aea - *bea)))
                    <= tol_rad
        }
        (
            Curve2d::LwPolyline {
                vertices: av,
                closed: ac,
            },
            Curve2d::LwPolyline {
                vertices: bv,
                closed: bc,
            },
        ) if ac == bc && av.len() == bv.len() => av.iter().zip(bv.iter()).all(|(va, vb)| {
            (va.x - vb.x).hypot(va.y - vb.y) <= tol && (va.bulge - vb.bulge).abs() <= 1e-5
        }),
        _ => false,
    }
}

/// Runs deterministic spatial-hashed 2D topology audit and overkill planning (`#40`, `#82`).
pub fn audit_topology_2d(
    entities: &[TopologyAuditEntity],
    dup_tol: f64,
    gap_min_tol: f64,
    gap_max_thresh: f64,
    overshoot_max_len: f64,
    check_annotation_collisions: bool,
    max_findings: usize,
) -> TopologyAuditReport2d {
    let mut duplicate_pairs = Vec::new();
    let mut collinear_overlap_pairs = Vec::new();
    let mut duplicate_erase_set = BTreeSet::new();
    let mut collinear_merge_plans = Vec::new();
    let mut absorbed_collinear = BTreeSet::new();
    let mut near_gap_pairs = Vec::new();
    let mut dangling_overshoots = Vec::new();
    let mut annotation_collisions = Vec::new();
    let mut evaluated_count = 0usize;
    let mut skipped_count = 0usize;

    // 1. Exact duplicates & collinear overlaps
    for i in 0..entities.len() {
        let ei = &entities[i];
        let Some(ref ci) = ei.curve else {
            if ei.bbox.is_some() {
                evaluated_count += 1;
            } else {
                skipped_count += 1;
            }
            continue;
        };
        evaluated_count += 1;
        for ej in entities.iter().skip(i + 1) {
            let Some(ref cj) = ej.curve else { continue };
            if !ei.layer.eq_ignore_ascii_case(&ej.layer) {
                continue;
            }
            if ei.entity_type == ej.entity_type && canonical_curve_key_match(ci, cj, dup_tol) {
                duplicate_erase_set.insert(ej.handle.clone());
                if duplicate_pairs.len() < max_findings {
                    duplicate_pairs.push(TopologyDuplicateFinding {
                        handle_a: ei.handle.clone(),
                        handle_b: ej.handle.clone(),
                        entity_type: ei.entity_type.clone(),
                        layer: ei.layer.clone(),
                        overlap_length: Some(curve_length_2d(ci)),
                        detail: "exact_duplicate".into(),
                    });
                }
                continue;
            }
            if let (Curve2d::Line { start: a0, end: a1 }, Curve2d::Line { start: b0, end: b1 }) =
                (ci, cj)
            {
                let da = a1.sub(*a0);
                let db = b1.sub(*b0);
                let la = da.norm();
                let lb = db.norm();
                if la <= 1e-9 || lb <= 1e-9 {
                    continue;
                }
                let ua = da.scale(1.0 / la);
                let ub = db.scale(1.0 / lb);
                if ua.cross(ub).abs() <= 1e-6 && ua.cross(b0.sub(*a0)).abs() <= dup_tol {
                    let tb0 = b0.sub(*a0).dot(ua);
                    let tb1 = b1.sub(*a0).dot(ua);
                    let min_b = tb0.min(tb1);
                    let max_b = tb0.max(tb1);
                    let ov = la.min(max_b) - 0.0f64.max(min_b);
                    if ov > dup_tol {
                        if collinear_overlap_pairs.len() < max_findings {
                            collinear_overlap_pairs.push(TopologyDuplicateFinding {
                                handle_a: ei.handle.clone(),
                                handle_b: ej.handle.clone(),
                                entity_type: "LINE".into(),
                                layer: ei.layer.clone(),
                                overlap_length: Some(ov),
                                detail: "collinear_partial_overlap".into(),
                            });
                        }
                        if !absorbed_collinear.contains(&ei.handle)
                            && !absorbed_collinear.contains(&ej.handle)
                        {
                            let u_min = 0.0f64.min(min_b);
                            let u_max = la.max(max_b);
                            absorbed_collinear.insert(ei.handle.clone());
                            absorbed_collinear.insert(ej.handle.clone());
                            collinear_merge_plans.push(TopologyCollinearMergePlan {
                                erase_handles: vec![ei.handle.clone(), ej.handle.clone()],
                                replacement_layer: ei.layer.clone(),
                                replacement_start: a0.add(ua.scale(u_min)),
                                replacement_end: a0.add(ua.scale(u_max)),
                            });
                        }
                    }
                }
            }
        }
    }

    // 2. Spatial-hashed endpoint scan for near gaps (`gap_min_tol < d <= gap_max_thresh`), skipping redundant duplicates
    let mut endpoints: Vec<(&str, Pt2)> = Vec::new();
    for e in entities {
        if duplicate_erase_set.contains(&e.handle) {
            continue;
        }
        match &e.curve {
            Some(Curve2d::Line { start, end }) => {
                endpoints.push((&e.handle, *start));
                endpoints.push((&e.handle, *end));
            }
            Some(Curve2d::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
            }) => {
                endpoints.push((
                    &e.handle,
                    Pt2 {
                        x: center.x + radius * start_angle_rad.cos(),
                        y: center.y + radius * start_angle_rad.sin(),
                    },
                ));
                endpoints.push((
                    &e.handle,
                    Pt2 {
                        x: center.x + radius * end_angle_rad.cos(),
                        y: center.y + radius * end_angle_rad.sin(),
                    },
                ));
            }
            Some(Curve2d::LwPolyline { vertices, closed }) if !*closed && vertices.len() >= 2 => {
                endpoints.push((
                    &e.handle,
                    Pt2 {
                        x: vertices[0].x,
                        y: vertices[0].y,
                    },
                ));
                let last = vertices.last().unwrap();
                endpoints.push((
                    &e.handle,
                    Pt2 {
                        x: last.x,
                        y: last.y,
                    },
                ));
            }
            _ => {}
        }
    }
    let cell = gap_max_thresh.max(1e-3);
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (idx, (_, pt)) in endpoints.iter().enumerate() {
        let gx = (pt.x / cell).floor() as i64;
        let gy = (pt.y / cell).floor() as i64;
        grid.entry((gx, gy)).or_default().push(idx);
    }
    let mut seen_gap_pairs = BTreeSet::new();
    for (i, (hi, pi)) in endpoints.iter().enumerate() {
        let gx = (pi.x / cell).floor() as i64;
        let gy = (pi.y / cell).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = grid.get(&(gx + dx, gy + dy)) {
                    for &j in bucket {
                        if j <= i {
                            continue;
                        }
                        let (hj, pj) = endpoints[j];
                        if *hi == hj {
                            continue;
                        }
                        let dist = pi.dist(pj);
                        if dist > gap_min_tol && dist <= gap_max_thresh {
                            let key = if *hi < hj { (*hi, hj) } else { (hj, *hi) };
                            if seen_gap_pairs.insert(key) && near_gap_pairs.len() < max_findings {
                                near_gap_pairs.push(TopologyNearGapFinding {
                                    handle_a: (*hi).to_string(),
                                    handle_b: hj.to_string(),
                                    point_a: *pi,
                                    point_b: pj,
                                    gap_distance: dist,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Short dangling overshoots past intersections
    if overshoot_max_len > gap_min_tol {
        for i in 0..entities.len() {
            let Some(Curve2d::Line { start, end }) = entities[i].curve else {
                continue;
            };
            for j in 0..entities.len() {
                if i == j {
                    continue;
                }
                let Some(ref cj) = entities[j].curve else {
                    continue;
                };
                if let Ok(hits) = compute_curve_intersections_2d(
                    &Curve2d::Line { start, end },
                    cj,
                    ExtendMode::None,
                    gap_min_tol.max(1e-7),
                ) {
                    for h in hits {
                        let d_start = h.point.dist(start);
                        let d_end = h.point.dist(end);
                        let (tail, ep) = if d_start < d_end {
                            (d_start, start)
                        } else {
                            (d_end, end)
                        };
                        if tail > gap_min_tol
                            && tail <= overshoot_max_len
                            && dangling_overshoots.len() < max_findings
                        {
                            dangling_overshoots.push(TopologyOvershootFinding {
                                handle: entities[i].handle.clone(),
                                cutting_handle: entities[j].handle.clone(),
                                free_endpoint: ep,
                                intersection_point: h.point,
                                tail_length: tail,
                            });
                        }
                    }
                }
            }
        }
    }

    // 4. Annotation bounding-box collisions (TEXT / MTEXT / DIMENSION)
    if check_annotation_collisions {
        let anns: Vec<&TopologyAuditEntity> = entities
            .iter()
            .filter(|e| {
                matches!(e.entity_type.as_str(), "TEXT" | "MTEXT" | "DIMENSION") && e.bbox.is_some()
            })
            .collect();
        for i in 0..anns.len() {
            let (min_a, max_a) = anns[i].bbox.unwrap();
            for j in (i + 1)..anns.len() {
                let (min_b, max_b) = anns[j].bbox.unwrap();
                let ox0 = min_a.x.max(min_b.x);
                let oy0 = min_a.y.max(min_b.y);
                let ox1 = max_a.x.min(max_b.x);
                let oy1 = max_a.y.min(max_b.y);
                if ox1 > ox0 + 1e-6
                    && oy1 > oy0 + 1e-6
                    && annotation_collisions.len() < max_findings
                {
                    annotation_collisions.push(TopologyCollisionFinding {
                        handle_a: anns[i].handle.clone(),
                        handle_b: anns[j].handle.clone(),
                        type_a: anns[i].entity_type.clone(),
                        type_b: anns[j].entity_type.clone(),
                        overlap_min: Pt2 { x: ox0, y: oy0 },
                        overlap_max: Pt2 { x: ox1, y: oy1 },
                    });
                }
            }
        }
    }

    TopologyAuditReport2d {
        evaluated_count,
        skipped_count,
        duplicate_pairs,
        collinear_overlap_pairs,
        duplicate_erase_handles: duplicate_erase_set.into_iter().collect(),
        collinear_merge_plans,
        near_gap_pairs,
        dangling_overshoots,
        annotation_collisions,
    }
}

// ============================================================================
// CAD-X3: Spatial Window/Polygon Selection, Revcloud, Boundary Tracing & QA
// ============================================================================

fn point_to_segment_distance_2d(p: Pt2, a: Pt2, b: Pt2) -> f64 {
    let ab = b.sub(a);
    let len2 = ab.x * ab.x + ab.y * ab.y;
    if len2 <= 1e-24 {
        return p.dist(a);
    }
    let t = (p.sub(a).dot(ab) / len2).clamp(0.0, 1.0);
    let proj = Pt2 {
        x: a.x + ab.x * t,
        y: a.y + ab.y * t,
    };
    p.dist(proj)
}

/// Returns `true` if `pt` lies inside `polygon` or within `tol` of its boundary.
pub fn point_in_polygon_2d(pt: Pt2, polygon: &[Pt2], tol: f64) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let tol = tol.max(1e-9);
    let n = polygon.len();
    for i in 0..n {
        let a = polygon[i];
        let b = polygon[(i + 1) % n];
        if point_to_segment_distance_2d(pt, a, b) <= tol {
            return true;
        }
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let vi = polygon[i];
        let vj = polygon[j];
        let crosses_y = (vi.y > pt.y) != (vj.y > pt.y);
        if crosses_y {
            let x_int = (vj.x - vi.x) * (pt.y - vi.y) / (vj.y - vi.y) + vi.x;
            if pt.x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Validates a simple non-self-intersecting 2D polygon (`>= 3` vertices) and returns its positive enclosed area.
pub fn validate_simple_polygon_2d(polygon: &[Pt2], tol: f64) -> Result<f64, GeometryError> {
    if polygon.len() < 3 {
        return Err(GeometryError::InvalidPolylineVertexCount {
            required: 3,
            actual: polygon.len(),
        });
    }
    for pt in polygon {
        if !pt.x.is_finite() || !pt.y.is_finite() {
            return Err(GeometryError::NonFiniteCoordinate { x: pt.x, y: pt.y });
        }
    }
    let tol = tol.max(1e-9);
    let n = polygon.len();
    for i in 0..n {
        let a = polygon[i];
        let b = polygon[(i + 1) % n];
        let len = a.dist(b);
        if len <= tol {
            return Err(GeometryError::DegeneratePolylineSegment {
                first: i,
                second: (i + 1) % n,
            });
        }
    }
    for i in 0..n {
        let seg_i = Curve2d::Line {
            start: polygon[i],
            end: polygon[(i + 1) % n],
        };
        for j in (i + 1)..n {
            let adjacent = j == i + 1 || (i == 0 && j + 1 == n);
            if adjacent {
                continue;
            }
            let seg_j = Curve2d::Line {
                start: polygon[j],
                end: polygon[(j + 1) % n],
            };
            if let Ok(hits) = compute_curve_intersections_2d(&seg_i, &seg_j, ExtendMode::None, tol)
            {
                if !hits.is_empty() {
                    return Err(GeometryError::InvalidMeasurement(
                        "selection polygon must not self-intersect".into(),
                    ));
                }
            }
        }
    }
    let mut area2 = 0.0;
    for i in 0..n {
        let a = polygon[i];
        let b = polygon[(i + 1) % n];
        area2 += a.x * b.y - b.x * a.y;
    }
    let area = 0.5 * area2.abs();
    if area <= 1e-10 {
        return Err(GeometryError::InvalidMeasurement(
            "selection polygon encloses zero area".into(),
        ));
    }
    Ok(area)
}

fn point_in_box_2d(pt: Pt2, min: Pt2, max: Pt2, tol: f64) -> bool {
    pt.x >= min.x - tol && pt.x <= max.x + tol && pt.y >= min.y - tol && pt.y <= max.y + tol
}

fn curve_representative_points_2d(curve: &Curve2d) -> Option<Vec<Pt2>> {
    match curve {
        Curve2d::Line { start, end } => Some(vec![
            *start,
            Pt2 {
                x: 0.5 * (start.x + end.x),
                y: 0.5 * (start.y + end.y),
            },
            *end,
        ]),
        Curve2d::Circle { center, radius } => {
            let mut pts = Vec::with_capacity(8);
            for k in 0..8 {
                let ang = (k as f64) * TAU / 8.0;
                pts.push(Pt2 {
                    x: center.x + radius * ang.cos(),
                    y: center.y + radius * ang.sin(),
                });
            }
            Some(pts)
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
            let mut pts = Vec::with_capacity(9);
            for k in 0..=8 {
                let ang = start_angle_rad + sweep * (k as f64) / 8.0;
                pts.push(Pt2 {
                    x: center.x + radius * ang.cos(),
                    y: center.y + radius * ang.sin(),
                });
            }
            Some(pts)
        }
        Curve2d::LwPolyline { vertices, closed } => {
            if vertices.is_empty() {
                return Some(Vec::new());
            }
            let segs = polyline_to_atomic_curves(vertices, *closed);
            if segs.is_empty() {
                return Some(vertices.iter().map(|v| Pt2 { x: v.x, y: v.y }).collect());
            }
            let mut pts = Vec::new();
            for s in segs {
                if let Some(sub) = curve_representative_points_2d(&s) {
                    pts.extend(sub);
                }
            }
            Some(pts)
        }
        Curve2d::Ellipse {
            center,
            major_axis,
            radius_ratio,
            start_angle_rad,
            end_angle_rad,
        } => Some(sample_ellipse_points(
            *center,
            *major_axis,
            *radius_ratio,
            *start_angle_rad,
            *end_angle_rad,
            16,
        )),
        Curve2d::Spline {
            fit_points,
            control_points,
            ..
        } => {
            let src = if fit_points.len() >= 2 {
                fit_points
            } else {
                control_points
            };
            Some(src.clone())
        }
        Curve2d::Ray { .. } | Curve2d::XLine { .. } => None,
    }
}

/// Evaluates whether a 2D curve matches a rectangular window (`crossing=false`: strict inside; `crossing=true`: inside or intersecting).
pub fn curve_in_window_2d(curve: &Curve2d, min: Pt2, max: Pt2, crossing: bool, tol: f64) -> bool {
    let tol = tol.max(1e-7);
    let inside_all = match curve_representative_points_2d(curve) {
        Some(pts) if !pts.is_empty() => pts.iter().all(|p| point_in_box_2d(*p, min, max, tol)),
        _ => false,
    };
    if !crossing {
        return inside_all;
    }
    if inside_all {
        return true;
    }
    if let Some(pts) = curve_representative_points_2d(curve) {
        if pts.iter().any(|p| point_in_box_2d(*p, min, max, tol)) {
            return true;
        }
    }
    let edges = [
        Curve2d::Line {
            start: Pt2 { x: min.x, y: min.y },
            end: Pt2 { x: max.x, y: min.y },
        },
        Curve2d::Line {
            start: Pt2 { x: max.x, y: min.y },
            end: Pt2 { x: max.x, y: max.y },
        },
        Curve2d::Line {
            start: Pt2 { x: max.x, y: max.y },
            end: Pt2 { x: min.x, y: max.y },
        },
        Curve2d::Line {
            start: Pt2 { x: min.x, y: max.y },
            end: Pt2 { x: min.x, y: min.y },
        },
    ];
    edges.iter().any(|edge| {
        compute_curve_intersections_2d(curve, edge, ExtendMode::None, tol)
            .is_ok_and(|hits| !hits.is_empty())
    })
}

/// Evaluates whether a 2D curve matches a simple closed polygon (`crossing=false`: strict inside; `crossing=true`: inside or intersecting).
pub fn curve_in_polygon_2d(curve: &Curve2d, polygon: &[Pt2], crossing: bool, tol: f64) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let tol = tol.max(1e-7);
    let n = polygon.len();
    let sample_pts = match curve_representative_points_2d(curve) {
        Some(pts) if !pts.is_empty() => pts,
        _ => {
            if !crossing {
                return false;
            }
            for i in 0..n {
                let edge = Curve2d::Line {
                    start: polygon[i],
                    end: polygon[(i + 1) % n],
                };
                if compute_curve_intersections_2d(curve, &edge, ExtendMode::None, tol)
                    .is_ok_and(|hits| !hits.is_empty())
                {
                    return true;
                }
            }
            return false;
        }
    };

    if !crossing {
        if !sample_pts
            .iter()
            .all(|p| point_in_polygon_2d(*p, polygon, tol))
        {
            return false;
        }
        // Reject if any atomic sub-segment crosses strictly to the outside of a non-convex polygon edge.
        let mut dense_ok = true;
        for edge_idx in 0..n {
            let edge = Curve2d::Line {
                start: polygon[edge_idx],
                end: polygon[(edge_idx + 1) % n],
            };
            if let Ok(hits) = compute_curve_intersections_2d(curve, &edge, ExtendMode::None, tol) {
                for hit in hits {
                    let on_boundary = (0..n).any(|k| {
                        point_to_segment_distance_2d(hit.point, polygon[k], polygon[(k + 1) % n])
                            <= tol
                    });
                    if !on_boundary {
                        dense_ok = false;
                        break;
                    }
                    // Verify midpoint perturbations when curve passes cleanly through boundary edge.
                    if let Curve2d::Line { start, end } = curve {
                        let d_end = hit.point.dist(*start).min(hit.point.dist(*end));
                        if d_end > tol * 2.0 {
                            let seg_dir = end.sub(*start);
                            let len = seg_dir.norm();
                            if len > tol * 4.0 {
                                let u = seg_dir.scale(tol * 2.0 / len);
                                let a = hit.point.sub(u);
                                let b = hit.point.add(u);
                                if !point_in_polygon_2d(a, polygon, tol)
                                    || !point_in_polygon_2d(b, polygon, tol)
                                {
                                    dense_ok = false;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if !dense_ok {
                return false;
            }
        }
        return true;
    }

    if sample_pts
        .iter()
        .any(|p| point_in_polygon_2d(*p, polygon, tol))
    {
        return true;
    }
    for i in 0..n {
        let edge = Curve2d::Line {
            start: polygon[i],
            end: polygon[(i + 1) % n],
        };
        if compute_curve_intersections_2d(curve, &edge, ExtendMode::None, tol)
            .is_ok_and(|hits| !hits.is_empty())
        {
            return true;
        }
    }
    false
}

/// Computes ordered intersection hits `(distance_along_fence, point)` between `curve` and an open polyline fence.
pub fn curve_fence_intersections_2d(curve: &Curve2d, fence: &[Pt2], tol: f64) -> Vec<(f64, Pt2)> {
    if fence.len() < 2 {
        return Vec::new();
    }
    let tol = tol.max(1e-7);
    let mut hits_out: Vec<(f64, Pt2)> = Vec::new();
    let mut cum_dist = 0.0;
    for w in fence.windows(2) {
        let seg_len = w[0].dist(w[1]);
        if seg_len <= 1e-12 {
            continue;
        }
        let seg = Curve2d::Line {
            start: w[0],
            end: w[1],
        };
        if let Ok(hits) = compute_curve_intersections_2d(curve, &seg, ExtendMode::None, tol) {
            let dir = w[1].sub(w[0]).scale(1.0 / seg_len);
            for h in hits {
                let along = h.point.sub(w[0]).dot(dir).clamp(0.0, seg_len);
                let total_d = cum_dist + along;
                if !hits_out.iter().any(|(prev_d, prev_p)| {
                    (prev_d - total_d).abs() <= tol && prev_p.dist(h.point) <= tol
                }) {
                    hits_out.push((total_d, h.point));
                }
            }
        }
        cum_dist += seg_len;
    }
    hits_out.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits_out
}

/// Generates closed counter-clockwise bulged `LWPOLYLINE` vertices for a 2D revision cloud (`#30`).
pub fn generate_revision_cloud_vertices_2d(
    boundary: &[Pt2],
    arc_chord_length: f64,
) -> Result<Vec<Vertex2d>, GeometryError> {
    if !arc_chord_length.is_finite() || arc_chord_length <= 1e-6 {
        return Err(GeometryError::InvalidMeasurement(
            "arc_chord_length must be positive and finite".into(),
        ));
    }
    let area = validate_simple_polygon_2d(boundary, 1e-6)?;
    let _ = area;

    // Ensure counter-clockwise orientation so positive bulge curves outward (to the right of v0->v1).
    let mut signed_area2 = 0.0;
    let n = boundary.len();
    for i in 0..n {
        let a = boundary[i];
        let b = boundary[(i + 1) % n];
        signed_area2 += a.x * b.y - b.x * a.y;
    }
    let ccw: Vec<Pt2> = if signed_area2 < 0.0 {
        boundary.iter().rev().copied().collect()
    } else {
        boundary.to_vec()
    };

    const REVCLOUD_OUTWARD_BULGE: f64 = 0.520567;
    let mut out = Vec::new();
    let mut perimeter = 0.0;
    for i in 0..n {
        perimeter += ccw[i].dist(ccw[(i + 1) % n]);
    }
    let est_arcs: usize = (0..n)
        .map(|i| {
            let edge_len = ccw[i].dist(ccw[(i + 1) % n]);
            (edge_len / arc_chord_length).round().max(1.0) as usize
        })
        .sum();
    if !(4..=2000).contains(&est_arcs) {
        return Err(GeometryError::InvalidMeasurement(format!(
            "revision cloud arc count {est_arcs} (perimeter {perimeter:.4}, chord {arc_chord_length:.4}) must be between 4 and 2000"
        )));
    }

    for i in 0..n {
        let a = ccw[i];
        let b = ccw[(i + 1) % n];
        let edge_len = a.dist(b);
        let divs = (edge_len / arc_chord_length).round().max(1.0) as usize;
        for step in 0..divs {
            let t = (step as f64) / (divs as f64);
            out.push(Vertex2d {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                bulge: REVCLOUD_OUTWARD_BULGE,
            });
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TracedBoundaryLoop2d {
    pub seed_point: Pt2,
    pub outer_vertices: Vec<Vertex2d>,
    pub island_loops: Vec<Vec<Vertex2d>>,
    pub gross_area_m2: f64,
    pub net_area_m2: f64,
    pub perimeter_m: f64,
}

#[derive(Clone, Debug)]
struct PlanarSeg2d {
    a: Pt2,
    b: Pt2,
    bulge_ab: f64,
    arc_center: Option<Pt2>,
    arc_radius: f64,
}

fn signed_area_and_perimeter_vertices(verts: &[Vertex2d]) -> (f64, f64) {
    let segs = polyline_to_atomic_curves(verts, true);
    let mut area2 = 0.0;
    let mut perim = 0.0;
    for s in segs {
        match s {
            Curve2d::Line { start, end } => {
                area2 += start.x * end.y - end.x * start.y;
                perim += start.dist(end);
            }
            Curve2d::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
            } => {
                // polyline_to_atomic_curves swaps start/end when b < 0, so inspect vertex bulge directly below;
                // fallback via chord + segment area works using sampled endpoints.
                let sweep = arc_sweep_ccw(start_angle_rad, end_angle_rad);
                perim += radius * sweep;
                let p0 = Pt2 {
                    x: center.x + radius * start_angle_rad.cos(),
                    y: center.y + radius * start_angle_rad.sin(),
                };
                let p1 = Pt2 {
                    x: center.x + radius * end_angle_rad.cos(),
                    y: center.y + radius * end_angle_rad.sin(),
                };
                area2 += p0.x * p1.y - p1.x * p0.y;
            }
            _ => {}
        }
    }
    // Exact Green's theorem with signed vertex bulges
    let mut signed_area = 0.0;
    let n = verts.len();
    for i in 0..n {
        let a = verts[i];
        let b = verts[(i + 1) % n];
        signed_area += 0.5 * (a.x * b.y - b.x * a.y);
        if a.bulge.abs() > 1e-9 {
            let chord = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            if chord > 1e-12 {
                let sweep = 4.0 * a.bulge.atan();
                let radius = chord * (1.0 + a.bulge * a.bulge) / (4.0 * a.bulge.abs());
                let seg_area = 0.5 * radius * radius * (sweep - sweep.sin());
                signed_area += seg_area;
            }
        }
    }
    let _ = area2;
    (signed_area, perim)
}

fn vertices_to_polygon_samples(verts: &[Vertex2d]) -> Vec<Pt2> {
    let mut pts = Vec::new();
    let n = verts.len();
    for i in 0..n {
        let a = verts[i];
        let b = verts[(i + 1) % n];
        pts.push(Pt2 { x: a.x, y: a.y });
        if let Some((center, radius, sa, ea)) = bulge_segment_to_arc(a, b) {
            let sweep = arc_sweep_ccw(sa, ea);
            for k in 1..4 {
                let frac = (k as f64) / 4.0;
                let ang = if a.bulge >= 0.0 {
                    sa + sweep * frac
                } else {
                    ea - sweep * frac
                };
                pts.push(Pt2 {
                    x: center.x + radius * ang.cos(),
                    y: center.y + radius * ang.sin(),
                });
            }
        }
    }
    pts
}

fn canonicalize_circle_as_vertices(center: Pt2, radius: f64) -> Vec<Vertex2d> {
    vec![
        Vertex2d {
            x: center.x - radius,
            y: center.y,
            bulge: 1.0,
        },
        Vertex2d {
            x: center.x + radius,
            y: center.y,
            bulge: 1.0,
        },
    ]
}

fn extract_minimal_planar_faces_2d(curves: &[Curve2d], fuzz_tol: f64) -> Vec<Vec<Vertex2d>> {
    let fuzz_tol = fuzz_tol.clamp(1e-6, 0.05);
    let mut raw_segs: Vec<Curve2d> = Vec::new();
    let mut face_loops: Vec<Vec<Vertex2d>> = Vec::new();

    for c in curves {
        match c {
            Curve2d::Circle { center, radius } if radius.is_finite() && *radius > 1e-6 => {
                // Also record full circle loop as candidate face, and split at any curve intersections below if needed.
                face_loops.push(canonicalize_circle_as_vertices(*center, *radius));
                raw_segs.push(Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: 0.0,
                    end_angle_rad: PI,
                });
                raw_segs.push(Curve2d::Arc {
                    center: *center,
                    radius: *radius,
                    start_angle_rad: PI,
                    end_angle_rad: TAU,
                });
            }
            Curve2d::Line { start, end } if start.dist(*end) > 1e-7 => raw_segs.push(c.clone()),
            Curve2d::Arc { radius, .. } if radius.is_finite() && *radius > 1e-6 => {
                raw_segs.push(c.clone())
            }
            Curve2d::LwPolyline { vertices, closed } => {
                raw_segs.extend(polyline_to_atomic_curves(vertices, *closed));
            }
            _ => {}
        }
    }

    // Split every line and arc segment at all mutual intersections (preserving circular arcs cleanly).
    let mut split_planar: Vec<PlanarSeg2d> = Vec::new();
    for i in 0..raw_segs.len() {
        let mut pts_on_seg: Vec<Pt2> = match &raw_segs[i] {
            Curve2d::Line { start, end } => vec![*start, *end],
            Curve2d::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
            } => vec![
                Pt2 {
                    x: center.x + radius * start_angle_rad.cos(),
                    y: center.y + radius * start_angle_rad.sin(),
                },
                Pt2 {
                    x: center.x + radius * end_angle_rad.cos(),
                    y: center.y + radius * end_angle_rad.sin(),
                },
            ],
            _ => continue,
        };
        for j in 0..raw_segs.len() {
            if i == j {
                continue;
            }
            if let Ok(hits) = compute_curve_intersections_2d(
                &raw_segs[i],
                &raw_segs[j],
                ExtendMode::None,
                fuzz_tol,
            ) {
                for h in hits {
                    pts_on_seg.push(h.point);
                }
            }
        }

        match &raw_segs[i] {
            Curve2d::Line { start, end } => {
                let d = end.sub(*start);
                let len = d.norm();
                if len <= 1e-9 {
                    continue;
                }
                let u = d.scale(1.0 / len);
                let mut params: Vec<(f64, Pt2)> = pts_on_seg
                    .into_iter()
                    .filter_map(|p| {
                        let t = p.sub(*start).dot(u);
                        if t >= -fuzz_tol && t <= len + fuzz_tol {
                            Some((t.clamp(0.0, len), p))
                        } else {
                            None
                        }
                    })
                    .collect();
                params.sort_by(|a, b| a.0.total_cmp(&b.0));
                params.dedup_by(|a, b| (a.0 - b.0).abs() <= fuzz_tol * 0.5);
                for w in params.windows(2) {
                    if w[0].1.dist(w[1].1) > fuzz_tol {
                        split_planar.push(PlanarSeg2d {
                            a: w[0].1,
                            b: w[1].1,
                            bulge_ab: 0.0,
                            arc_center: None,
                            arc_radius: 0.0,
                        });
                    }
                }
            }
            Curve2d::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
            } => {
                let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
                let s0 = norm_angle_0_2pi(*start_angle_rad);
                let mut params: Vec<f64> = pts_on_seg
                    .into_iter()
                    .filter_map(|p| {
                        let ang = norm_angle_0_2pi((p.y - center.y).atan2(p.x - center.x));
                        let rel = norm_angle_0_2pi(ang - s0);
                        if rel <= sweep + 1e-5 {
                            Some(rel.clamp(0.0, sweep))
                        } else if (TAU - rel) <= 1e-5 {
                            Some(0.0)
                        } else {
                            None
                        }
                    })
                    .collect();
                params.push(0.0);
                params.push(sweep);
                params.sort_by(|a, b| a.total_cmp(b));
                params.dedup_by(|a, b| ((*a - *b).abs() * radius) <= fuzz_tol * 0.5);
                for w in params.windows(2) {
                    let sub_sweep = w[1] - w[0];
                    if sub_sweep * radius <= fuzz_tol {
                        continue;
                    }
                    let a_ang = s0 + w[0];
                    let b_ang = s0 + w[1];
                    let pa = Pt2 {
                        x: center.x + radius * a_ang.cos(),
                        y: center.y + radius * a_ang.sin(),
                    };
                    let pb = Pt2 {
                        x: center.x + radius * b_ang.cos(),
                        y: center.y + radius * b_ang.sin(),
                    };
                    split_planar.push(PlanarSeg2d {
                        a: pa,
                        b: pb,
                        bulge_ab: (sub_sweep * 0.25).tan(),
                        arc_center: Some(*center),
                        arc_radius: *radius,
                    });
                }
            }
            _ => {}
        }
    }

    // Weld endpoints within `fuzz_tol` into discrete graph nodes.
    let mut nodes: Vec<Pt2> = Vec::new();
    let intern_node = |pt: Pt2, nodes: &mut Vec<Pt2>| -> usize {
        if let Some((idx, _)) = nodes
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.dist(pt).total_cmp(&b.dist(pt)))
            .filter(|(_, p)| p.dist(pt) <= fuzz_tol)
        {
            idx
        } else {
            nodes.push(pt);
            nodes.len() - 1
        }
    };

    #[derive(Clone, Copy)]
    struct HalfEdge {
        from: usize,
        to: usize,
        twin: usize,
        out_angle: f64,
        bulge: f64,
    }

    let mut half_edges: Vec<HalfEdge> = Vec::new();
    let mut seen_undirected: BTreeSet<(usize, usize, i64)> = BTreeSet::new();

    for seg in split_planar {
        let u = intern_node(seg.a, &mut nodes);
        let v = intern_node(seg.b, &mut nodes);
        if u == v {
            continue;
        }
        let pa = nodes[u];
        let pb = nodes[v];
        if pa.dist(pb) <= fuzz_tol * 0.5 && seg.bulge_ab.abs() < 1e-6 {
            continue;
        }
        let key_pair = if u < v { (u, v) } else { (v, u) };
        let b_quant = (seg.bulge_ab.abs() * 10000.0).round() as i64;
        if !seen_undirected.insert((key_pair.0, key_pair.1, b_quant)) {
            continue;
        }
        let (out_uv, out_vu) = if let Some(c) = seg.arc_center {
            let _ = seg.arc_radius;
            let ang_a = (pa.y - c.y).atan2(pa.x - c.x);
            let ang_b = (pb.y - c.y).atan2(pb.x - c.x);
            let tangent_fwd = norm_angle_0_2pi(ang_a + PI * 0.5);
            let tangent_rev = norm_angle_0_2pi(ang_b - PI * 0.5);
            (tangent_fwd, tangent_rev)
        } else {
            let d = pb.sub(pa);
            (
                norm_angle_0_2pi(d.y.atan2(d.x)),
                norm_angle_0_2pi((-d.y).atan2(-d.x)),
            )
        };
        let idx_uv = half_edges.len();
        let idx_vu = idx_uv + 1;
        half_edges.push(HalfEdge {
            from: u,
            to: v,
            twin: idx_vu,
            out_angle: out_uv,
            bulge: seg.bulge_ab,
        });
        half_edges.push(HalfEdge {
            from: v,
            to: u,
            twin: idx_uv,
            out_angle: out_vu,
            bulge: -seg.bulge_ab,
        });
    }

    if half_edges.is_empty() {
        return face_loops;
    }

    // Build CCW-sorted outgoing edge adjacency per node, then prune dead-end twigs iteratively.
    let mut active = vec![true; half_edges.len()];
    loop {
        let mut changed = false;
        let mut deg = vec![0usize; nodes.len()];
        for (i, e) in half_edges.iter().enumerate() {
            if active[i] {
                deg[e.from] += 1;
            }
        }
        for i in 0..half_edges.len() {
            if active[i] && (deg[half_edges[i].from] <= 1 || deg[half_edges[i].to] <= 1) {
                active[i] = false;
                active[half_edges[i].twin] = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, e) in half_edges.iter().enumerate() {
        if active[i] {
            outgoing[e.from].push(i);
        }
    }
    for adj in &mut outgoing {
        adj.sort_by(|&a, &b| half_edges[a].out_angle.total_cmp(&half_edges[b].out_angle));
    }

    // Build position lookup of each half-edge inside its `from` node's sorted `outgoing` list.
    let mut pos_in_out = vec![0usize; half_edges.len()];
    for adj in &outgoing {
        for (pos, &e_idx) in adj.iter().enumerate() {
            pos_in_out[e_idx] = pos;
        }
    }

    // Walk all minimal faces taking tightest LEFT turn `(pos(twin) - 1) mod degree`.
    let mut visited = vec![false; half_edges.len()];
    for start_e in 0..half_edges.len() {
        if !active[start_e] || visited[start_e] {
            continue;
        }
        let mut curr = start_e;
        let mut loop_edges = Vec::new();
        let mut guard = 0usize;
        let closed_ok = loop {
            if visited[curr] {
                break curr == start_e && !loop_edges.is_empty();
            }
            visited[curr] = true;
            loop_edges.push(curr);
            guard += 1;
            if guard > half_edges.len() + 2 {
                break false;
            }
            let twin = half_edges[curr].twin;
            let v = half_edges[curr].to;
            let adj = &outgoing[v];
            if adj.len() < 2 {
                break false;
            }
            let twin_pos = pos_in_out[twin];
            let next_pos = if twin_pos == 0 {
                adj.len() - 1
            } else {
                twin_pos - 1
            };
            curr = adj[next_pos];
            if curr == start_e {
                break true;
            }
        };
        if !closed_ok || loop_edges.len() < 2 {
            continue;
        }
        let verts: Vec<Vertex2d> = loop_edges
            .iter()
            .map(|&ei| {
                let e = half_edges[ei];
                let p = nodes[e.from];
                Vertex2d {
                    x: p.x,
                    y: p.y,
                    bulge: e.bulge,
                }
            })
            .collect();
        let (signed_area, _) = signed_area_and_perimeter_vertices(&verts);
        if signed_area > 1e-8 {
            face_loops.push(verts);
        }
    }

    // Deduplicate identical face loops (e.g., an isolated circle present both as raw circle and split arcs).
    let mut deduped: Vec<(Vec<Vertex2d>, f64)> = Vec::new();
    for f in face_loops {
        let (sa, _) = signed_area_and_perimeter_vertices(&f);
        if sa <= 1e-8 {
            continue;
        }
        let poly = vertices_to_polygon_samples(&f);
        let cx = poly.iter().map(|p| p.x).sum::<f64>() / (poly.len().max(1) as f64);
        let cy = poly.iter().map(|p| p.y).sum::<f64>() / (poly.len().max(1) as f64);
        let duplicate = deduped.iter().any(|(prev_f, prev_sa)| {
            (prev_sa - sa).abs() <= fuzz_tol.max(1e-5) && prev_f.len() == f.len() && {
                let prev_poly = vertices_to_polygon_samples(prev_f);
                let pcx =
                    prev_poly.iter().map(|p| p.x).sum::<f64>() / (prev_poly.len().max(1) as f64);
                let pcy =
                    prev_poly.iter().map(|p| p.y).sum::<f64>() / (prev_poly.len().max(1) as f64);
                (cx - pcx).hypot(cy - pcy) <= fuzz_tol.max(1e-4)
            }
        });
        if !duplicate {
            deduped.push((f, sa));
        }
    }
    deduped.into_iter().map(|(f, _)| f).collect()
}

/// Traces minimal closed 2D `LWPOLYLINE` loops enclosing each supplied `seed_point` from intersecting curves (`#61`).
pub fn trace_closed_boundary_loops_2d(
    curves: &[Curve2d],
    seed_points: &[Pt2],
    detect_islands: bool,
    fuzz_tol: f64,
) -> Result<(Vec<TracedBoundaryLoop2d>, Vec<Pt2>), GeometryError> {
    if seed_points.is_empty() {
        return Err(GeometryError::InvalidMeasurement(
            "boundary_trace requires at least one seed point".into(),
        ));
    }
    let faces = extract_minimal_planar_faces_2d(curves, fuzz_tol);
    let mut face_infos: Vec<(Vec<Vertex2d>, Vec<Pt2>, f64, f64)> = faces
        .into_iter()
        .filter_map(|verts| {
            let poly = vertices_to_polygon_samples(&verts);
            if poly.len() < 2 {
                return None;
            }
            let (area, perim) = signed_area_and_perimeter_vertices(&verts);
            if area <= 1e-8 || !area.is_finite() {
                return None;
            }
            Some((verts, poly, area, perim))
        })
        .collect();
    face_infos.sort_by(|a, b| a.2.total_cmp(&b.2));

    let mut traced = Vec::new();
    let mut failed_seeds = Vec::new();

    for &seed in seed_points {
        // Minimal-area face containing `seed`. Also check closed Curve2d primitives directly as containment fallback.
        let mut enclosing: Vec<usize> = face_infos
            .iter()
            .enumerate()
            .filter(|(_, (_, poly, _, _))| {
                poly.len() >= 3 && point_in_polygon_2d(seed, poly, fuzz_tol.max(1e-7))
            })
            .map(|(idx, _)| idx)
            .collect();

        if enclosing.is_empty() {
            failed_seeds.push(seed);
            continue;
        }
        // Smallest area face enclosing `seed` is the tightest cell around `seed`.
        enclosing.sort_by(|&i, &j| face_infos[i].2.total_cmp(&face_infos[j].2));
        let outer_idx = enclosing[0];
        let (ref outer_verts, ref outer_poly, gross_area, perim) = face_infos[outer_idx];

        let mut islands = Vec::new();
        let mut island_area = 0.0;
        if detect_islands && outer_poly.len() >= 3 {
            for (j, (iverts, ipoly, iarea, _)) in face_infos.iter().enumerate() {
                if j == outer_idx || *iarea >= gross_area - 1e-7 {
                    continue;
                }
                if !ipoly.is_empty()
                    && !point_in_polygon_2d(seed, ipoly, 1e-7)
                    && ipoly
                        .iter()
                        .all(|p| point_in_polygon_2d(*p, outer_poly, 1e-6))
                {
                    islands.push(iverts.clone());
                    island_area += *iarea;
                }
            }
        }
        traced.push(TracedBoundaryLoop2d {
            seed_point: seed,
            outer_vertices: outer_verts.clone(),
            island_loops: islands,
            gross_area_m2: gross_area,
            net_area_m2: (gross_area - island_area).max(0.0),
            perimeter_m: perim,
        });
    }

    Ok((traced, failed_seeds))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryGapDiagnostic2d {
    pub handle: String,
    pub gap_start: Pt2,
    pub gap_end: Pt2,
    pub gap_distance_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundarySelfIntersectionDiagnostic2d {
    pub handle: String,
    pub point: Pt2,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryClosureValidation2d {
    pub all_boundaries_valid: bool,
    pub valid_closed_loops_count: usize,
    pub open_gap_diagnostics: Vec<BoundaryGapDiagnostic2d>,
    pub self_intersections: Vec<BoundarySelfIntersectionDiagnostic2d>,
    pub island_containment_errors: Vec<String>,
    pub net_valid_area_m2: f64,
}

type ClosedBoundaryResult = Result<(f64, Vec<Pt2>), Option<(Pt2, Pt2, f64)>>;

fn closed_curve_area_and_polygon_2d(curve: &Curve2d, max_gap_m: f64) -> ClosedBoundaryResult {
    match curve {
        Curve2d::Circle { center, radius } if radius.is_finite() && *radius > 1e-7 => {
            let mut poly = Vec::with_capacity(24);
            for k in 0..24 {
                let a = (k as f64) * TAU / 24.0;
                poly.push(Pt2 {
                    x: center.x + radius * a.cos(),
                    y: center.y + radius * a.sin(),
                });
            }
            Ok((PI * radius * radius, poly))
        }
        Curve2d::LwPolyline { vertices, closed } => {
            if vertices.len() < 2 {
                return Err(None);
            }
            let first = Pt2 {
                x: vertices[0].x,
                y: vertices[0].y,
            };
            let last_v = vertices.last().unwrap();
            let last = Pt2 {
                x: last_v.x,
                y: last_v.y,
            };
            let gap = first.dist(last);
            if !*closed && gap > 1e-6 {
                if gap <= max_gap_m {
                    return Err(Some((last, first, gap)));
                }
                return Err(Some((last, first, gap)));
            }
            let effective: Vec<Vertex2d> = if !*closed && gap <= 1e-6 && vertices.len() >= 3 {
                vertices[..vertices.len() - 1].to_vec()
            } else {
                vertices.clone()
            };
            if effective.len() < 3 && effective.iter().all(|v| v.bulge.abs() <= 1e-9) {
                return Err(None);
            }
            let (sa, _) = signed_area_and_perimeter_vertices(&effective);
            let poly = vertices_to_polygon_samples(&effective);
            Ok((sa.abs(), poly))
        }
        Curve2d::Line { start, end } => Err(Some((*start, *end, start.dist(*end)))),
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            let p0 = Pt2 {
                x: center.x + radius * start_angle_rad.cos(),
                y: center.y + radius * start_angle_rad.sin(),
            };
            let p1 = Pt2 {
                x: center.x + radius * end_angle_rad.cos(),
                y: center.y + radius * end_angle_rad.sin(),
            };
            Err(Some((p0, p1, p0.dist(p1))))
        }
        Curve2d::Ellipse {
            center,
            major_axis,
            radius_ratio,
            start_angle_rad,
            end_angle_rad,
        } => {
            let sweep = (*end_angle_rad - *start_angle_rad).abs();
            if (sweep - TAU).abs() > 1e-4 {
                let pts = sample_ellipse_points(
                    *center,
                    *major_axis,
                    *radius_ratio,
                    *start_angle_rad,
                    *end_angle_rad,
                    24,
                );
                let p0 = pts[0];
                let p1 = *pts.last().unwrap();
                return Err(Some((p0, p1, p0.dist(p1))));
            }
            let a = major_axis.norm();
            let b = a * radius_ratio;
            let pts = sample_ellipse_points(*center, *major_axis, *radius_ratio, 0.0, TAU, 32);
            Ok((PI * a * b, pts))
        }
        _ => Err(None),
    }
}

/// Validates boundary watertight closure, self-intersections, and island containment (`#62`).
pub fn validate_boundaries_and_islands_2d(
    outer_curves: &[(String, Curve2d)],
    island_curves: &[(String, Curve2d)],
    max_gap_m: f64,
) -> BoundaryClosureValidation2d {
    let max_gap_m = max_gap_m.max(1e-6);
    let mut open_gap_diagnostics = Vec::new();
    let mut self_intersections = Vec::new();
    let mut island_containment_errors = Vec::new();
    let mut valid_closed_loops_count = 0usize;
    let mut valid_outer_loops: Vec<(String, f64, Vec<Pt2>)> = Vec::new();
    let mut valid_island_loops: Vec<(String, f64, Vec<Pt2>)> = Vec::new();

    let check_self_intersection =
        |handle: &str, curve: &Curve2d, out: &mut Vec<BoundarySelfIntersectionDiagnostic2d>| {
            if let Curve2d::LwPolyline { vertices, closed } = curve {
                let segs = polyline_to_atomic_curves(vertices, *closed);
                for i in 0..segs.len() {
                    for j in (i + 1)..segs.len() {
                        let adjacent = j == i + 1 || (*closed && i == 0 && j + 1 == segs.len());
                        if adjacent {
                            continue;
                        }
                        if let Ok(hits) = compute_curve_intersections_2d(
                            &segs[i],
                            &segs[j],
                            ExtendMode::None,
                            1e-6,
                        ) {
                            for h in hits {
                                out.push(BoundarySelfIntersectionDiagnostic2d {
                                    handle: handle.to_string(),
                                    point: h.point,
                                    detail: format!("non-adjacent segments {i} and {j} intersect"),
                                });
                            }
                        }
                    }
                }
            }
        };

    for (handle, curve) in outer_curves {
        let pre_si = self_intersections.len();
        check_self_intersection(handle, curve, &mut self_intersections);
        let has_si = self_intersections.len() > pre_si;
        match closed_curve_area_and_polygon_2d(curve, max_gap_m) {
            Ok((area, poly)) => {
                if !has_si && area > 1e-9 {
                    valid_closed_loops_count += 1;
                    valid_outer_loops.push((handle.clone(), area, poly));
                }
            }
            Err(Some((gs, ge, dist))) => {
                open_gap_diagnostics.push(BoundaryGapDiagnostic2d {
                    handle: handle.clone(),
                    gap_start: gs,
                    gap_end: ge,
                    gap_distance_m: dist,
                });
            }
            Err(None) => {
                island_containment_errors.push(format!(
                    "outer boundary '{handle}' has degenerate or unsupported geometry"
                ));
            }
        }
    }

    for (handle, curve) in island_curves {
        let pre_si = self_intersections.len();
        check_self_intersection(handle, curve, &mut self_intersections);
        let has_si = self_intersections.len() > pre_si;
        match closed_curve_area_and_polygon_2d(curve, max_gap_m) {
            Ok((area, poly)) => {
                if !has_si && area > 1e-9 {
                    valid_closed_loops_count += 1;
                    valid_island_loops.push((handle.clone(), area, poly));
                }
            }
            Err(Some((gs, ge, dist))) => {
                open_gap_diagnostics.push(BoundaryGapDiagnostic2d {
                    handle: handle.clone(),
                    gap_start: gs,
                    gap_end: ge,
                    gap_distance_m: dist,
                });
            }
            Err(None) => {
                island_containment_errors.push(format!(
                    "island boundary '{handle}' has degenerate or unsupported geometry"
                ));
            }
        }
    }

    let mut valid_island_area_sum = 0.0;
    for (ih, iarea, ipoly) in &valid_island_loops {
        let contained = valid_outer_loops.iter().any(|(_, oarea, opoly)| {
            *iarea < *oarea && ipoly.iter().all(|p| point_in_polygon_2d(*p, opoly, 1e-5))
        });
        if !contained {
            island_containment_errors.push(format!(
                "island loop '{ih}' is not strictly enclosed within any valid outer boundary"
            ));
        } else {
            valid_island_area_sum += *iarea;
        }
    }

    let outer_area_sum: f64 = valid_outer_loops.iter().map(|(_, a, _)| *a).sum();
    let net_valid_area_m2 = (outer_area_sum - valid_island_area_sum).max(0.0);
    let all_boundaries_valid = open_gap_diagnostics.is_empty()
        && self_intersections.is_empty()
        && island_containment_errors.is_empty()
        && valid_closed_loops_count > 0;

    BoundaryClosureValidation2d {
        all_boundaries_valid,
        valid_closed_loops_count,
        open_gap_diagnostics,
        self_intersections,
        island_containment_errors,
        net_valid_area_m2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fillet_chamfer_trim_extend_join_break_and_qa() {
        let l1_s = Pt2 { x: 0.0, y: 0.0 };
        let l1_e = Pt2 { x: 10.0, y: 0.0 };
        let l2_s = Pt2 { x: 10.0, y: 0.0 };
        let l2_e = Pt2 { x: 10.0, y: 10.0 };

        let fil = fillet_lines_2d(l1_s, l1_e, l2_s, l2_e, 2.0, true, None, None, 1e-6).unwrap();
        assert!((fil.intersection_point.x - 10.0).abs() < 1e-9);
        let (f1s, f1e) = fil.first_trimmed.unwrap();
        assert!((f1s.x - 0.0).abs() < 1e-9 && (f1e.x - 8.0).abs() < 1e-9);
        let Some(Curve2d::Arc { center, radius, .. }) = fil.fillet_arc else {
            panic!("expected arc")
        };
        assert!((center.x - 8.0).abs() < 1e-9 && (center.y - 2.0).abs() < 1e-9);
        assert!((radius - 2.0).abs() < 1e-9);

        let chm = chamfer_lines_2d(l1_s, l1_e, l2_s, l2_e, 2.0, 3.0, true, None, None).unwrap();
        assert!(
            (chm.chamfer_line.0.x - 8.0).abs() < 1e-9 && (chm.chamfer_line.1.y - 3.0).abs() < 1e-9
        );

        let target = Curve2d::Line {
            start: Pt2 { x: 0.0, y: 5.0 },
            end: Pt2 { x: 10.0, y: 5.0 },
        };
        let cutter = Curve2d::Line {
            start: Pt2 { x: 6.0, y: 0.0 },
            end: Pt2 { x: 6.0, y: 10.0 },
        };
        let trimmed = trim_curve_2d(&target, &[cutter], Pt2 { x: 8.5, y: 5.0 }, 1e-6).unwrap();
        assert!(
            matches!(trimmed, TrimResult2d::Modified(Curve2d::Line { end, .. }) if (end.x - 6.0).abs() < 1e-6)
        );

        let open_line = Curve2d::Line {
            start: Pt2 { x: 0.0, y: 5.0 },
            end: Pt2 { x: 4.0, y: 5.0 },
        };
        let bnd = Curve2d::Line {
            start: Pt2 { x: 9.0, y: 0.0 },
            end: Pt2 { x: 9.0, y: 10.0 },
        };
        let ext = extend_curve_2d(&open_line, &[bnd], EndSelector::End, None, 1e-6).unwrap();
        assert!(matches!(ext, Curve2d::Line { end, .. } if (end.x - 9.0).abs() < 1e-6));

        let joined = join_curves_to_polyline_2d(
            &[
                Curve2d::Line {
                    start: Pt2 { x: 0.0, y: 0.0 },
                    end: Pt2 { x: 4.0, y: 0.0 },
                },
                Curve2d::Line {
                    start: Pt2 { x: 4.0, y: 0.0 },
                    end: Pt2 { x: 4.0, y: 3.0 },
                },
            ],
            1e-4,
        )
        .unwrap();
        assert_eq!(joined.0.len(), 3);
        assert!(!joined.1);

        let broken = break_curve_2d(&target, Pt2 { x: 4.0, y: 5.0 }, None, 1e-6).unwrap();
        assert_eq!(broken.len(), 2);

        let qa = audit_topology_2d(
            &[
                TopologyAuditEntity {
                    handle: "1".into(),
                    layer: "0".into(),
                    entity_type: "LINE".into(),
                    curve: Some(Curve2d::Line {
                        start: Pt2 { x: 0.0, y: 0.0 },
                        end: Pt2 { x: 5.0, y: 0.0 },
                    }),
                    bbox: None,
                },
                TopologyAuditEntity {
                    handle: "2".into(),
                    layer: "0".into(),
                    entity_type: "LINE".into(),
                    curve: Some(Curve2d::Line {
                        start: Pt2 { x: 0.0, y: 0.0 },
                        end: Pt2 { x: 5.0, y: 0.0 },
                    }),
                    bbox: None,
                },
                TopologyAuditEntity {
                    handle: "3".into(),
                    layer: "0".into(),
                    entity_type: "LINE".into(),
                    curve: Some(Curve2d::Line {
                        start: Pt2 { x: 5.002, y: 0.0 },
                        end: Pt2 { x: 10.0, y: 0.0 },
                    }),
                    bbox: None,
                },
            ],
            1e-5,
            1e-6,
            0.01,
            0.05,
            true,
            100,
        );
        assert_eq!(qa.duplicate_pairs.len(), 1);
        assert_eq!(qa.near_gap_pairs.len(), 1);
    }

    #[test]
    fn cad_x3_geometry_selection_revcloud_trace_and_boundary_qa() {
        // 1. Window vs Crossing-Window exact diagonal line check
        let win_min = Pt2 { x: 2.0, y: 2.0 };
        let win_max = Pt2 { x: 6.0, y: 6.0 };
        let inside_line = Curve2d::Line {
            start: Pt2 { x: 3.0, y: 3.0 },
            end: Pt2 { x: 5.0, y: 5.0 },
        };
        let crossing_diag = Curve2d::Line {
            start: Pt2 { x: 0.0, y: 4.0 },
            end: Pt2 { x: 4.0, y: 8.0 }, // crosses (2,6) edge! Wait: at x=2, y=6; at x=1.5, y=5.5; check (0,5)->(5,10) misses!
        };
        let missing_diag = Curve2d::Line {
            start: Pt2 { x: 0.0, y: 5.0 },
            end: Pt2 { x: 3.0, y: 8.0 }, // AABB (0..3, 5..8) overlaps window (2..6, 2..6), but segment satisfies y = x + 5 > 6 at x>=2!
        };
        let thru_diag = Curve2d::Line {
            start: Pt2 { x: 1.0, y: 4.0 },
            end: Pt2 { x: 5.0, y: 8.0 }, // at x=3, y=6 (on edge), at x=2, y=5 (inside)!
        };
        assert!(curve_in_window_2d(
            &inside_line,
            win_min,
            win_max,
            false,
            1e-6
        ));
        assert!(curve_in_window_2d(&thru_diag, win_min, win_max, true, 1e-6));
        assert!(!curve_in_window_2d(
            &thru_diag, win_min, win_max, false, 1e-6
        ));
        assert!(!curve_in_window_2d(
            &missing_diag,
            win_min,
            win_max,
            true,
            1e-6
        ));
        let _ = crossing_diag;

        // 2. L-shaped Polygon Selection + Open Fence
        let l_poly = vec![
            Pt2 { x: 0.0, y: 0.0 },
            Pt2 { x: 10.0, y: 0.0 },
            Pt2 { x: 10.0, y: 4.0 },
            Pt2 { x: 4.0, y: 4.0 },
            Pt2 { x: 4.0, y: 10.0 },
            Pt2 { x: 0.0, y: 10.0 },
        ];
        assert!(validate_simple_polygon_2d(&l_poly, 1e-6).unwrap() > 60.0);
        assert!(!curve_in_polygon_2d(&inside_line, &l_poly, false, 1e-6));
        let inside_l = Curve2d::Circle {
            center: Pt2 { x: 2.0, y: 2.0 },
            radius: 1.0,
        };
        assert!(curve_in_polygon_2d(&inside_l, &l_poly, false, 1e-6));
        let fence = vec![Pt2 { x: -1.0, y: 2.0 }, Pt2 { x: 5.0, y: 2.0 }];
        let hits = curve_fence_intersections_2d(&inside_l, &fence, 1e-6);
        assert_eq!(hits.len(), 2);
        assert!((hits[0].0 - 2.0).abs() < 1e-6);
        assert!((hits[1].0 - 4.0).abs() < 1e-6);

        // 3. Revision cloud CW input -> normalized CCW with outward bulges
        let cw_rect = vec![
            Pt2 { x: 0.0, y: 0.0 },
            Pt2 { x: 0.0, y: 4.0 },
            Pt2 { x: 6.0, y: 4.0 },
            Pt2 { x: 6.0, y: 0.0 },
        ];
        let rev_verts = generate_revision_cloud_vertices_2d(&cw_rect, 1.0).unwrap();
        assert_eq!(rev_verts.len(), 20);
        for s in polyline_to_atomic_curves(&rev_verts, true) {
            if let Curve2d::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
            } = s
            {
                let mid_ang = start_angle_rad + 0.5 * arc_sweep_ccw(start_angle_rad, end_angle_rad);
                let mx = center.x + radius * mid_ang.cos();
                let my = center.y + radius * mid_ang.sin();
                // Midpoint must be outside interior strictly inside [0.1..5.9, 0.1..3.9]
                assert!(!(mx > 0.05 && mx < 5.95 && my > 0.05 && my < 3.95));
            } else {
                panic!("expected arc segment in revcloud");
            }
        }

        // 4. Planar boundary trace with overshoots and interior island
        let lines = vec![
            Curve2d::Line {
                start: Pt2 { x: -1.0, y: 0.0 },
                end: Pt2 { x: 11.0, y: 0.0 },
            },
            Curve2d::Line {
                start: Pt2 { x: 10.0, y: -1.0 },
                end: Pt2 { x: 10.0, y: 9.0 },
            },
            Curve2d::Line {
                start: Pt2 { x: 11.0, y: 8.0 },
                end: Pt2 { x: -1.0, y: 8.0 },
            },
            Curve2d::Line {
                start: Pt2 { x: 0.0, y: 9.0 },
                end: Pt2 { x: 0.0, y: -1.0 },
            },
            Curve2d::LwPolyline {
                vertices: vec![
                    Vertex2d {
                        x: 2.0,
                        y: 2.0,
                        bulge: 0.0,
                    },
                    Vertex2d {
                        x: 4.0,
                        y: 2.0,
                        bulge: 0.0,
                    },
                    Vertex2d {
                        x: 4.0,
                        y: 4.0,
                        bulge: 0.0,
                    },
                    Vertex2d {
                        x: 2.0,
                        y: 4.0,
                        bulge: 0.0,
                    },
                ],
                closed: true,
            },
        ];
        let (traced, failed) =
            trace_closed_boundary_loops_2d(&lines, &[Pt2 { x: 7.0, y: 5.0 }], true, 1e-4).unwrap();
        assert!(failed.is_empty());
        assert_eq!(traced.len(), 1);
        assert!((traced[0].gross_area_m2 - 80.0).abs() < 1e-5);
        assert_eq!(traced[0].island_loops.len(), 1);
        assert!((traced[0].net_area_m2 - 76.0).abs() < 1e-5);

        // 5. Boundary validation: valid vs open gap & exterior island
        let outer = Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: 0.0,
                    y: 0.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 10.0,
                    y: 0.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 10.0,
                    y: 8.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 0.0,
                    y: 8.0,
                    bulge: 0.0,
                },
            ],
            closed: true,
        };
        let valid_island = Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: 2.0,
                    y: 2.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 4.0,
                    y: 2.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 4.0,
                    y: 4.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 2.0,
                    y: 4.0,
                    bulge: 0.0,
                },
            ],
            closed: true,
        };
        let ok_rep = validate_boundaries_and_islands_2d(
            &[("OUT1".into(), outer.clone())],
            &[("ISL1".into(), valid_island)],
            0.05,
        );
        assert!(ok_rep.all_boundaries_valid);
        assert!((ok_rep.net_valid_area_m2 - 76.0).abs() < 1e-6);

        let gap_island = Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: 12.0,
                    y: 0.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 14.0,
                    y: 0.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 14.0,
                    y: 2.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 12.02,
                    y: 0.0,
                    bulge: 0.0,
                },
            ],
            closed: false,
        };
        let bad_rep = validate_boundaries_and_islands_2d(
            &[("OUT1".into(), outer)],
            &[("BAD1".into(), gap_island)],
            0.05,
        );
        assert!(!bad_rep.all_boundaries_valid);
        assert_eq!(bad_rep.open_gap_diagnostics.len(), 1);
    }

    #[test]
    fn cad_x5_curve_area_distance_angle_and_section_properties_benchmarks() {
        // 1. #71 Bulged semicircle D-shape: width 4m, top semicircle R=2m -> perimeter = 4 + 2*pi
        let d_poly = Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: 0.0,
                    y: 0.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 4.0,
                    y: 0.0,
                    bulge: 1.0,
                },
            ],
            closed: true,
        };
        let cm = measure_curve_metrics_2d(&d_poly, true).unwrap();
        assert!((cm.length_m - (4.0 + TAU)).abs() < 1e-9);
        assert_eq!(cm.segments.len(), 2);
        assert_eq!(cm.segments[1].kind, "arc");
        assert!((cm.segments[1].radius_m.unwrap() - 2.0).abs() < 1e-9);
        assert!((cm.segments[1].sagitta_m.unwrap() - 2.0).abs() < 1e-9);

        // 2. #72 Closed area & perimeter with island subtraction
        let outer = Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: 100.0,
                    y: 200.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 110.0,
                    y: 200.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 110.0,
                    y: 206.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 100.0,
                    y: 206.0,
                    bulge: 0.0,
                },
            ],
            closed: true,
        };
        let hole = Curve2d::Circle {
            center: Pt2 { x: 105.0, y: 203.0 },
            radius: 1.0,
        };
        let area_rep = measure_closed_area_and_perimeter_2d(
            &[("SLAB".into(), outer.clone())],
            &[("OPEN".into(), hole.clone())],
            Some(0.25),
        )
        .unwrap();
        let expected_net = 60.0 - PI;
        assert!((area_rep.gross_area_m2 - 60.0).abs() < 1e-9);
        assert!((area_rep.holes_area_m2 - PI).abs() < 1e-9);
        assert!((area_rep.net_area_m2 - expected_net).abs() < 1e-9);
        assert!((area_rep.computed_volume_m3.unwrap() - expected_net * 0.25).abs() < 1e-9);
        assert!((area_rep.centroid_m.x - 105.0).abs() < 1e-9);
        assert!((area_rep.centroid_m.y - 203.0).abs() < 1e-9);

        // 3. #75 Exact Section Properties: Rectangle, Hollow Circle, Asymmetric L-Section (shifted at UTM scale)
        let rect_utm = Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: 500_000.0,
                    y: 4_500_000.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 500_000.4,
                    y: 4_500_000.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 500_000.4,
                    y: 4_500_000.8,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 500_000.0,
                    y: 4_500_000.8,
                    bulge: 0.0,
                },
            ],
            closed: true,
        };
        let sp_rect = compute_section_properties_2d(&rect_utm, &[]).unwrap();
        let b = 500_000.4_f64 - 500_000.0_f64;
        let h = 4_500_000.8_f64 - 4_500_000.0_f64;
        assert!((sp_rect.area_m2 - 0.32).abs() < 1e-8);
        assert!((sp_rect.area_m2 - b * h).abs() < 1e-12);
        assert!((sp_rect.ixx_centroid_m4 - b * h.powi(3) / 12.0).abs() < 1e-12);
        assert!((sp_rect.iyy_centroid_m4 - h * b.powi(3) / 12.0).abs() < 1e-12);
        assert!(sp_rect.ixy_centroid_m4.abs() < 1e-12);
        assert!((sp_rect.wx_min_m3 - (b * h.powi(2) / 6.0)).abs() < 1e-9);

        let outer_c = Curve2d::Circle {
            center: Pt2 { x: 2.0, y: 3.0 },
            radius: 0.5,
        };
        let inner_c = Curve2d::Circle {
            center: Pt2 { x: 2.0, y: 3.0 },
            radius: 0.3,
        };
        let sp_ring = compute_section_properties_2d(&outer_c, &[inner_c]).unwrap();
        let exact_ring_i = PI * (0.5_f64.powi(4) - 0.3_f64.powi(4)) / 4.0;
        assert!((sp_ring.area_m2 - PI * (0.25 - 0.09)).abs() < 1e-10);
        assert!((sp_ring.ixx_centroid_m4 - exact_ring_i).abs() < 1e-10);
        assert!((sp_ring.iyy_centroid_m4 - exact_ring_i).abs() < 1e-10);

        // L-section: 0.6x0.2 bottom flange + 0.2x0.8 left web (combined [0,0]->[0.6,0]->[0.6,0.2]->[0.2,0.2]->[0.2,1.0]->[0,1.0])
        let l_sec = Curve2d::LwPolyline {
            vertices: vec![
                Vertex2d {
                    x: 0.0,
                    y: 0.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 0.6,
                    y: 0.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 0.6,
                    y: 0.2,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 0.2,
                    y: 0.2,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 0.2,
                    y: 1.0,
                    bulge: 0.0,
                },
                Vertex2d {
                    x: 0.0,
                    y: 1.0,
                    bulge: 0.0,
                },
            ],
            closed: true,
        };
        let sp_l = compute_section_properties_2d(&l_sec, &[]).unwrap();
        // Part1: [0,0.6]x[0,0.2] A1=0.12 cx1=0.3 cy1=0.1; Part2: [0,0.2]x[0.2,1.0] A2=0.16 cx2=0.1 cy2=0.6
        let a_exp = 0.28_f64;
        let cx_exp = (0.12 * 0.3 + 0.16 * 0.1) / a_exp;
        let cy_exp = (0.12 * 0.1 + 0.16 * 0.6) / a_exp;
        let ixx_exp = (0.6 * 0.2_f64.powi(3) / 12.0 + 0.12 * (0.1 - cy_exp).powi(2))
            + (0.2 * 0.8_f64.powi(3) / 12.0 + 0.16 * (0.6 - cy_exp).powi(2));
        let iyy_exp = (0.2 * 0.6_f64.powi(3) / 12.0 + 0.12 * (0.3 - cx_exp).powi(2))
            + (0.8 * 0.2_f64.powi(3) / 12.0 + 0.16 * (0.1 - cx_exp).powi(2));
        let ixy_exp =
            0.12 * (0.3 - cx_exp) * (0.1 - cy_exp) + 0.16 * (0.1 - cx_exp) * (0.6 - cy_exp);
        assert!((sp_l.area_m2 - a_exp).abs() < 1e-12);
        assert!((sp_l.centroid_x_m - cx_exp).abs() < 1e-12);
        assert!((sp_l.centroid_y_m - cy_exp).abs() < 1e-12);
        assert!((sp_l.ixx_centroid_m4 - ixx_exp).abs() < 1e-12);
        assert!((sp_l.iyy_centroid_m4 - iyy_exp).abs() < 1e-12);
        assert!((sp_l.ixy_centroid_m4 - ixy_exp).abs() < 1e-12);
        assert!(
            (sp_l.i_principal_max_m4 + sp_l.i_principal_min_m4 - (ixx_exp + iyy_exp)).abs() < 1e-12
        );

        // 4. #73 Distance & #74 Angle/Curvature
        let c1 = Curve2d::Circle {
            center: Pt2 { x: 0.0, y: 0.0 },
            radius: 1.0,
        };
        let c2 = Curve2d::Circle {
            center: Pt2 { x: 5.0, y: 0.0 },
            radius: 1.5,
        };
        let dm = measure_distance_2d(None, None, Some(&c1), Some(&c2)).unwrap();
        assert!((dm.distance_2d_m - 2.5).abs() < 1e-9);
        assert!(!dm.entities_intersect);
        assert!((dm.witness_point_a_m.x - 1.0).abs() < 1e-9);
        assert!((dm.witness_point_b_m.x - 3.5).abs() < 1e-9);

        let l_hor = Curve2d::Line {
            start: Pt2 { x: 0.0, y: 0.0 },
            end: Pt2 { x: 4.0, y: 0.0 },
        };
        let l_ver = Curve2d::Line {
            start: Pt2 { x: 2.0, y: -1.0 },
            end: Pt2 { x: 2.0, y: 3.0 },
        };
        let ang = measure_angle_and_curvature_2d(&l_hor, None, Some(&l_ver), None, 1e-4).unwrap();
        assert!(ang.is_perpendicular.unwrap());
        assert!(!ang.is_parallel.unwrap());
        assert!((ang.acute_angle_deg.unwrap() - 90.0).abs() < 1e-9);
        assert!((ang.intersection_point_m.unwrap().x - 2.0).abs() < 1e-9);
    }
}

// =============================================================================
// CAD-X5 (#71-#75) Curve Metrics, Closed Area, Clearance Distance, Angle & 2D Section Properties
// =============================================================================

// 16-point Gauss-Legendre nodes and weights on [-1, 1]
const GL16_NODES: [f64; 16] = [
    -0.989_400_934_991_649_9,
    -0.944_575_023_073_232_6,
    -0.865_631_202_387_831_8,
    -0.755_404_408_355_003,
    -0.617_876_244_402_643_8,
    -0.458_016_777_657_227_4,
    -0.281_603_550_779_258_9,
    -0.095_012_509_837_637_44,
    0.095_012_509_837_637_44,
    0.281_603_550_779_258_9,
    0.458_016_777_657_227_4,
    0.617_876_244_402_643_8,
    0.755_404_408_355_003,
    0.865_631_202_387_831_8,
    0.944_575_023_073_232_6,
    0.989_400_934_991_649_9,
];

const GL16_WEIGHTS: [f64; 16] = [
    0.027_152_459_411_754_096,
    0.062_253_523_938_647_89,
    0.095_158_511_682_492_79,
    0.124_628_971_255_533_88,
    0.149_595_988_816_576_73,
    0.169_156_519_395_002_54,
    0.182_603_415_044_923_59,
    0.189_450_610_455_068_5,
    0.189_450_610_455_068_5,
    0.182_603_415_044_923_59,
    0.169_156_519_395_002_54,
    0.149_595_988_816_576_73,
    0.124_628_971_255_533_88,
    0.095_158_511_682_492_79,
    0.062_253_523_938_647_89,
    0.027_152_459_411_754_096,
];

fn ellipse_arc_length_2d(
    major_axis: Pt2,
    radius_ratio: f64,
    start_angle_rad: f64,
    end_angle_rad: f64,
) -> f64 {
    let a = major_axis.norm();
    let b = a * radius_ratio.abs();
    if !a.is_finite() || !b.is_finite() || a <= 1e-12 {
        return 0.0;
    }
    let sweep = arc_sweep_ccw(start_angle_rad, end_angle_rad);
    let sub_steps = 4usize;
    let dt_sub = sweep / (sub_steps as f64);
    let mut total = 0.0;
    for k in 0..sub_steps {
        let t0 = start_angle_rad + (k as f64) * dt_sub;
        let t1 = t0 + dt_sub;
        let mid = 0.5 * (t0 + t1);
        let half = 0.5 * (t1 - t0);
        for (&xi, &wi) in GL16_NODES.iter().zip(GL16_WEIGHTS.iter()) {
            let t = mid + half * xi;
            let ds = ((-a * t.sin()).powi(2) + (b * t.cos()).powi(2)).sqrt();
            total += wi * ds * half;
        }
    }
    total
}

fn ellipse_point_at_param_2d(center: Pt2, major_axis: Pt2, radius_ratio: f64, t: f64) -> Pt2 {
    let a = major_axis.norm();
    if a <= 1e-15 {
        return center;
    }
    let ux = major_axis.x / a;
    let uy = major_axis.y / a;
    let vx = -uy;
    let vy = ux;
    let b = a * radius_ratio;
    let lx = a * t.cos();
    let ly = b * t.sin();
    Pt2 {
        x: center.x + ux * lx + vx * ly,
        y: center.y + uy * lx + vy * ly,
    }
}

fn ellipse_derivative_at_param_2d(major_axis: Pt2, radius_ratio: f64, t: f64) -> Pt2 {
    let a = major_axis.norm();
    if a <= 1e-15 {
        return Pt2 { x: 0.0, y: 0.0 };
    }
    let ux = major_axis.x / a;
    let uy = major_axis.y / a;
    let vx = -uy;
    let vy = ux;
    let b = a * radius_ratio;
    let dlx = -a * t.sin();
    let dly = b * t.cos();
    Pt2 {
        x: ux * dlx + vx * dly,
        y: uy * dlx + vy * dly,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveSegmentMetric2d {
    pub index: usize,
    pub kind: String,
    pub start: Pt2,
    pub end: Pt2,
    pub length_m: f64,
    pub chord_length_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sagitta_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<Pt2>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveMeasurement2d {
    pub length_m: f64,
    pub chord_length_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sagitta_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_angle_deg: Option<f64>,
    pub is_closed: bool,
    pub segments: Vec<CurveSegmentMetric2d>,
}

/// Computes exact SI curve length and segment breakdown (`#71`) for a 2D curve.
pub fn measure_curve_metrics_2d(
    curve: &Curve2d,
    include_segments: bool,
) -> Result<CurveMeasurement2d, GeometryError> {
    match curve {
        Curve2d::Line { start, end } => {
            let len = start.dist(*end);
            let segs = if include_segments {
                vec![CurveSegmentMetric2d {
                    index: 0,
                    kind: "line".into(),
                    start: *start,
                    end: *end,
                    length_m: len,
                    chord_length_m: len,
                    radius_m: None,
                    sagitta_m: None,
                    sweep_angle_deg: None,
                    center: None,
                }]
            } else {
                Vec::new()
            };
            Ok(CurveMeasurement2d {
                length_m: len,
                chord_length_m: len,
                sagitta_m: None,
                radius_m: None,
                sweep_angle_deg: None,
                is_closed: false,
                segments: segs,
            })
        }
        Curve2d::Circle { center, radius } => {
            if !radius.is_finite() || *radius <= 0.0 {
                return Err(GeometryError::InvalidMeasurement(
                    "circle radius must be finite and > 0".into(),
                ));
            }
            let len = TAU * radius;
            let start = Pt2 {
                x: center.x + radius,
                y: center.y,
            };
            let segs = if include_segments {
                vec![CurveSegmentMetric2d {
                    index: 0,
                    kind: "circle".into(),
                    start,
                    end: start,
                    length_m: len,
                    chord_length_m: 0.0,
                    radius_m: Some(*radius),
                    sagitta_m: Some(2.0 * radius),
                    sweep_angle_deg: Some(360.0),
                    center: Some(*center),
                }]
            } else {
                Vec::new()
            };
            Ok(CurveMeasurement2d {
                length_m: len,
                chord_length_m: 0.0,
                sagitta_m: Some(2.0 * radius),
                radius_m: Some(*radius),
                sweep_angle_deg: Some(360.0),
                is_closed: true,
                segments: segs,
            })
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            if !radius.is_finite() || *radius <= 0.0 {
                return Err(GeometryError::InvalidMeasurement(
                    "arc radius must be finite and > 0".into(),
                ));
            }
            let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
            let len = radius * sweep;
            let p0 = Pt2 {
                x: center.x + radius * start_angle_rad.cos(),
                y: center.y + radius * start_angle_rad.sin(),
            };
            let p1 = Pt2 {
                x: center.x + radius * end_angle_rad.cos(),
                y: center.y + radius * end_angle_rad.sin(),
            };
            let chord = p0.dist(p1);
            let sagitta = radius * (1.0 - (0.5 * sweep).cos());
            let sweep_deg = sweep.to_degrees();
            let segs = if include_segments {
                vec![CurveSegmentMetric2d {
                    index: 0,
                    kind: "arc".into(),
                    start: p0,
                    end: p1,
                    length_m: len,
                    chord_length_m: chord,
                    radius_m: Some(*radius),
                    sagitta_m: Some(sagitta),
                    sweep_angle_deg: Some(sweep_deg),
                    center: Some(*center),
                }]
            } else {
                Vec::new()
            };
            Ok(CurveMeasurement2d {
                length_m: len,
                chord_length_m: chord,
                sagitta_m: Some(sagitta),
                radius_m: Some(*radius),
                sweep_angle_deg: Some(sweep_deg),
                is_closed: false,
                segments: segs,
            })
        }
        Curve2d::LwPolyline { vertices, closed } => {
            if vertices.is_empty() {
                return Err(GeometryError::InvalidMeasurement(
                    "empty polyline cannot be measured".into(),
                ));
            }
            let n = vertices.len();
            let seg_count = if *closed { n } else { n.saturating_sub(1) };
            let mut total_len = 0.0;
            let mut segs = Vec::with_capacity(if include_segments { seg_count } else { 0 });
            for i in 0..seg_count {
                let v0 = vertices[i];
                let v1 = vertices[(i + 1) % n];
                let p0 = Pt2 { x: v0.x, y: v0.y };
                let p1 = Pt2 { x: v1.x, y: v1.y };
                let chord = p0.dist(p1);
                if let Some((center, radius, sa, ea)) = bulge_segment_to_arc(v0, v1) {
                    let sweep = arc_sweep_ccw(sa, ea);
                    let len = radius * sweep;
                    let sagitta = radius * (1.0 - (0.5 * sweep).cos());
                    total_len += len;
                    if include_segments {
                        segs.push(CurveSegmentMetric2d {
                            index: i,
                            kind: "arc".into(),
                            start: p0,
                            end: p1,
                            length_m: len,
                            chord_length_m: chord,
                            radius_m: Some(radius),
                            sagitta_m: Some(sagitta),
                            sweep_angle_deg: Some(sweep.to_degrees()),
                            center: Some(center),
                        });
                    }
                } else {
                    total_len += chord;
                    if include_segments {
                        segs.push(CurveSegmentMetric2d {
                            index: i,
                            kind: "line".into(),
                            start: p0,
                            end: p1,
                            length_m: chord,
                            chord_length_m: chord,
                            radius_m: None,
                            sagitta_m: None,
                            sweep_angle_deg: None,
                            center: None,
                        });
                    }
                }
            }
            let first = Pt2 {
                x: vertices[0].x,
                y: vertices[0].y,
            };
            let last = Pt2 {
                x: vertices[n - 1].x,
                y: vertices[n - 1].y,
            };
            let eff_closed = *closed || (n >= 2 && first.dist(last) <= 1e-6);
            let chord_overall = if eff_closed { 0.0 } else { first.dist(last) };
            Ok(CurveMeasurement2d {
                length_m: total_len,
                chord_length_m: chord_overall,
                sagitta_m: None,
                radius_m: None,
                sweep_angle_deg: None,
                is_closed: eff_closed,
                segments: segs,
            })
        }
        Curve2d::Ellipse {
            center,
            major_axis,
            radius_ratio,
            start_angle_rad,
            end_angle_rad,
        } => {
            let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
            let len =
                ellipse_arc_length_2d(*major_axis, *radius_ratio, *start_angle_rad, *end_angle_rad);
            let p0 =
                ellipse_point_at_param_2d(*center, *major_axis, *radius_ratio, *start_angle_rad);
            let p1 = ellipse_point_at_param_2d(*center, *major_axis, *radius_ratio, *end_angle_rad);
            let closed = (sweep - TAU).abs() <= 1e-4;
            let chord = if closed { 0.0 } else { p0.dist(p1) };
            let segs = if include_segments {
                vec![CurveSegmentMetric2d {
                    index: 0,
                    kind: "ellipse".into(),
                    start: p0,
                    end: p1,
                    length_m: len,
                    chord_length_m: chord,
                    radius_m: Some(major_axis.norm()),
                    sagitta_m: None,
                    sweep_angle_deg: Some(sweep.to_degrees()),
                    center: Some(*center),
                }]
            } else {
                Vec::new()
            };
            Ok(CurveMeasurement2d {
                length_m: len,
                chord_length_m: chord,
                sagitta_m: None,
                radius_m: Some(major_axis.norm()),
                sweep_angle_deg: Some(sweep.to_degrees()),
                is_closed: closed,
                segments: segs,
            })
        }
        Curve2d::Spline {
            fit_points,
            control_points,
            closed,
        } => {
            let pts = if !fit_points.is_empty() {
                fit_points
            } else {
                control_points
            };
            if pts.len() < 2 {
                return Err(GeometryError::InvalidMeasurement(
                    "spline requires at least 2 points".into(),
                ));
            }
            let len = curve_length_2d(curve);
            let mut segs = Vec::new();
            if include_segments {
                for (i, w) in pts.windows(2).enumerate() {
                    let sl = w[0].dist(w[1]);
                    segs.push(CurveSegmentMetric2d {
                        index: i,
                        kind: "spline_segment".into(),
                        start: w[0],
                        end: w[1],
                        length_m: sl,
                        chord_length_m: sl,
                        radius_m: None,
                        sagitta_m: None,
                        sweep_angle_deg: None,
                        center: None,
                    });
                }
                if *closed && pts.len() >= 3 {
                    let sl = pts.last().unwrap().dist(pts[0]);
                    segs.push(CurveSegmentMetric2d {
                        index: pts.len() - 1,
                        kind: "spline_segment".into(),
                        start: *pts.last().unwrap(),
                        end: pts[0],
                        length_m: sl,
                        chord_length_m: sl,
                        radius_m: None,
                        sagitta_m: None,
                        sweep_angle_deg: None,
                        center: None,
                    });
                }
            }
            let chord = if *closed {
                0.0
            } else {
                pts[0].dist(*pts.last().unwrap())
            };
            Ok(CurveMeasurement2d {
                length_m: len,
                chord_length_m: chord,
                sagitta_m: None,
                radius_m: None,
                sweep_angle_deg: None,
                is_closed: *closed,
                segments: segs,
            })
        }
        Curve2d::Ray { .. } | Curve2d::XLine { .. } => Err(GeometryError::InvalidMeasurement(
            "infinite RAY/XLINE has unbounded length".into(),
        )),
    }
}

#[derive(Debug, Clone)]
struct RawLoopMoments {
    area_signed: f64,
    perimeter: f64,
    mx_raw: f64, // \iint (y - y0) dA
    my_raw: f64, // \iint (x - x0) dA
    ixx_raw: f64,
    iyy_raw: f64,
    ixy_raw: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    poly_samples: Vec<Pt2>,
}

fn accumulate_parametric_segment(
    acc: &mut RawLoopMoments,
    origin: Pt2,
    t_start: f64,
    t_end: f64,
    sub_steps: usize,
    eval: impl Fn(f64) -> (Pt2, Pt2),
) {
    let dt = (t_end - t_start) / (sub_steps as f64);
    for k in 0..sub_steps {
        let a = t_start + (k as f64) * dt;
        let b = a + dt;
        let (pa, _) = eval(a);
        let (pb, _) = eval(b);
        for ep in [pa, pb] {
            acc.min_x = acc.min_x.min(ep.x);
            acc.min_y = acc.min_y.min(ep.y);
            acc.max_x = acc.max_x.max(ep.x);
            acc.max_y = acc.max_y.max(ep.y);
        }
        let mid = 0.5 * (a + b);
        let half = 0.5 * (b - a);
        for (&xi, &wi) in GL16_NODES.iter().zip(GL16_WEIGHTS.iter()) {
            let t = mid + half * xi;
            let (pt, dpt) = eval(t);
            let dx = dpt.x * half;
            let dy = dpt.y * half;
            let x = pt.x - origin.x;
            let y = pt.y - origin.y;

            acc.perimeter += wi * (dpt.x.hypot(dpt.y) * half.abs());
            acc.area_signed += wi * 0.5 * (x * dy - y * dx);
            acc.my_raw += wi * 0.5 * x * x * dy;
            acc.mx_raw += wi * (-0.5) * y * y * dx;
            acc.iyy_raw += wi * (1.0 / 3.0) * x * x * x * dy;
            acc.ixx_raw += wi * (-1.0 / 3.0) * y * y * y * dx;
            acc.ixy_raw += wi * 0.25 * (x * x * y * dy - x * y * y * dx);

            acc.min_x = acc.min_x.min(pt.x);
            acc.min_y = acc.min_y.min(pt.y);
            acc.max_x = acc.max_x.max(pt.x);
            acc.max_y = acc.max_y.max(pt.y);
        }
    }
}

fn integrate_closed_curve_moments(
    curve: &Curve2d,
    origin: Pt2,
) -> Result<RawLoopMoments, GeometryError> {
    let mut acc = RawLoopMoments {
        area_signed: 0.0,
        perimeter: 0.0,
        mx_raw: 0.0,
        my_raw: 0.0,
        ixx_raw: 0.0,
        iyy_raw: 0.0,
        ixy_raw: 0.0,
        min_x: f64::INFINITY,
        min_y: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        max_y: f64::NEG_INFINITY,
        poly_samples: Vec::new(),
    };

    match curve {
        Curve2d::Circle { center, radius } => {
            if !radius.is_finite() || *radius <= 1e-9 {
                return Err(GeometryError::InvalidMeasurement(
                    "circle radius must be finite and positive".into(),
                ));
            }
            accumulate_parametric_segment(&mut acc, origin, 0.0, TAU, 4, |t| {
                (
                    Pt2 {
                        x: center.x + radius * t.cos(),
                        y: center.y + radius * t.sin(),
                    },
                    Pt2 {
                        x: -radius * t.sin(),
                        y: radius * t.cos(),
                    },
                )
            });
            acc.min_x = center.x - radius;
            acc.min_y = center.y - radius;
            acc.max_x = center.x + radius;
            acc.max_y = center.y + radius;
            for k in 0..32 {
                let a = (k as f64) * TAU / 32.0;
                acc.poly_samples.push(Pt2 {
                    x: center.x + radius * a.cos(),
                    y: center.y + radius * a.sin(),
                });
            }
        }
        Curve2d::Ellipse {
            center,
            major_axis,
            radius_ratio,
            start_angle_rad,
            end_angle_rad,
        } => {
            let sweep = (*end_angle_rad - *start_angle_rad).abs();
            if (sweep - TAU).abs() > 1e-4 {
                return Err(GeometryError::InvalidMeasurement(
                    "ellipse must be closed for area or section properties".into(),
                ));
            }
            accumulate_parametric_segment(&mut acc, origin, 0.0, TAU, 4, |t| {
                (
                    ellipse_point_at_param_2d(*center, *major_axis, *radius_ratio, t),
                    ellipse_derivative_at_param_2d(*major_axis, *radius_ratio, t),
                )
            });
            let half_w = major_axis.x.hypot(radius_ratio * major_axis.y);
            let half_h = major_axis.y.hypot(radius_ratio * major_axis.x);
            acc.min_x = center.x - half_w;
            acc.max_x = center.x + half_w;
            acc.min_y = center.y - half_h;
            acc.max_y = center.y + half_h;
            acc.poly_samples =
                sample_ellipse_points(*center, *major_axis, *radius_ratio, 0.0, TAU, 32);
        }
        Curve2d::LwPolyline { vertices, closed } => {
            if vertices.len() < 2 {
                return Err(GeometryError::InvalidMeasurement(
                    "closed polyline requires at least 2 vertices".into(),
                ));
            }
            let first = Pt2 {
                x: vertices[0].x,
                y: vertices[0].y,
            };
            let last_pt = Pt2 {
                x: vertices.last().unwrap().x,
                y: vertices.last().unwrap().y,
            };
            let gap = first.dist(last_pt);
            if !*closed && gap > 1e-6 {
                return Err(GeometryError::InvalidMeasurement(format!(
                    "polyline is open (end-to-start gap={gap:.6} m)"
                )));
            }
            let eff: &[Vertex2d] = if !*closed && gap <= 1e-6 && vertices.len() >= 3 {
                &vertices[..vertices.len() - 1]
            } else {
                vertices
            };
            if eff.len() < 2 || (eff.len() == 2 && eff.iter().all(|v| v.bulge.abs() <= 1e-9)) {
                return Err(GeometryError::InvalidMeasurement(
                    "degenerate closed polyline with zero enclosed area".into(),
                ));
            }
            for i in 0..eff.len() {
                let v0 = eff[i];
                let v1 = eff[(i + 1) % eff.len()];
                let p0 = Pt2 { x: v0.x, y: v0.y };
                let p1 = Pt2 { x: v1.x, y: v1.y };
                if let Some((center, radius, sa, ea)) = bulge_segment_to_arc(v0, v1) {
                    let sweep = arc_sweep_ccw(sa, ea);
                    let (t0, t1) = if v0.bulge >= 0.0 {
                        (sa, sa + sweep)
                    } else {
                        (ea, ea - sweep)
                    };
                    let sub = ((sweep / (PI * 0.5)).ceil() as usize).clamp(1, 4);
                    accumulate_parametric_segment(&mut acc, origin, t0, t1, sub, |t| {
                        (
                            Pt2 {
                                x: center.x + radius * t.cos(),
                                y: center.y + radius * t.sin(),
                            },
                            Pt2 {
                                x: -radius * t.sin(),
                                y: radius * t.cos(),
                            },
                        )
                    });
                    // Check cardinal extrema inside swept arc
                    let lo = t0.min(t1);
                    let hi = t0.max(t1);
                    for cardinal_k in -4..=8 {
                        let c_ang = (cardinal_k as f64) * (PI * 0.5);
                        if c_ang >= lo - 1e-9 && c_ang <= hi + 1e-9 {
                            let cp = Pt2 {
                                x: center.x + radius * c_ang.cos(),
                                y: center.y + radius * c_ang.sin(),
                            };
                            acc.min_x = acc.min_x.min(cp.x);
                            acc.min_y = acc.min_y.min(cp.y);
                            acc.max_x = acc.max_x.max(cp.x);
                            acc.max_y = acc.max_y.max(cp.y);
                        }
                    }
                } else {
                    accumulate_parametric_segment(&mut acc, origin, 0.0, 1.0, 1, |t| {
                        (
                            Pt2 {
                                x: p0.x + (p1.x - p0.x) * t,
                                y: p0.y + (p1.y - p0.y) * t,
                            },
                            Pt2 {
                                x: p1.x - p0.x,
                                y: p1.y - p0.y,
                            },
                        )
                    });
                }
            }
            acc.poly_samples = vertices_to_polygon_samples(eff);
        }
        Curve2d::Spline {
            fit_points,
            control_points,
            closed,
        } => {
            let pts = if !fit_points.is_empty() {
                fit_points
            } else {
                control_points
            };
            if pts.len() < 3 || (!*closed && pts[0].dist(*pts.last().unwrap()) > 1e-6) {
                return Err(GeometryError::InvalidMeasurement(
                    "spline must be closed with >= 3 points".into(),
                ));
            }
            for i in 0..pts.len() {
                let p0 = pts[i];
                let p1 = pts[(i + 1) % pts.len()];
                accumulate_parametric_segment(&mut acc, origin, 0.0, 1.0, 1, |t| {
                    (
                        Pt2 {
                            x: p0.x + (p1.x - p0.x) * t,
                            y: p0.y + (p1.y - p0.y) * t,
                        },
                        Pt2 {
                            x: p1.x - p0.x,
                            y: p1.y - p0.y,
                        },
                    )
                });
            }
            acc.poly_samples = pts.clone();
        }
        _ => {
            return Err(GeometryError::InvalidMeasurement(
                "entity type cannot define a closed planar region".into(),
            ))
        }
    }

    if acc.area_signed.abs() <= 1e-12 || !acc.area_signed.is_finite() {
        return Err(GeometryError::InvalidMeasurement(
            "closed loop has zero or non-finite area".into(),
        ));
    }

    // Normalize orientation sign (+1 if CCW, -1 if CW)
    let sign = if acc.area_signed >= 0.0 { 1.0 } else { -1.0 };
    acc.area_signed *= sign;
    acc.mx_raw *= sign;
    acc.my_raw *= sign;
    acc.ixx_raw *= sign;
    acc.iyy_raw *= sign;
    acc.ixy_raw *= sign;
    Ok(acc)
}

fn pick_curve_origin(curve: &Curve2d) -> Pt2 {
    match curve {
        Curve2d::Circle { center, .. } | Curve2d::Ellipse { center, .. } => *center,
        Curve2d::LwPolyline { vertices, .. } => vertices
            .first()
            .map(|v| Pt2 { x: v.x, y: v.y })
            .unwrap_or(Pt2 { x: 0.0, y: 0.0 }),
        Curve2d::Spline {
            fit_points,
            control_points,
            ..
        } => fit_points
            .first()
            .or_else(|| control_points.first())
            .copied()
            .unwrap_or(Pt2 { x: 0.0, y: 0.0 }),
        Curve2d::Line { start, .. } => *start,
        Curve2d::Arc { center, .. }
        | Curve2d::Ray { base: center, .. }
        | Curve2d::XLine { base: center, .. } => *center,
    }
}

/// Computes positive area, perimeter, and exact 2D centroid for one closed loop (`#72`).
pub fn measure_single_closed_loop_2d(curve: &Curve2d) -> Result<(f64, f64, Pt2), GeometryError> {
    let origin = pick_curve_origin(curve);
    let m = integrate_closed_curve_moments(curve, origin)?;
    let cx = origin.x + m.my_raw / m.area_signed;
    let cy = origin.y + m.mx_raw / m.area_signed;
    Ok((m.area_signed, m.perimeter, Pt2 { x: cx, y: cy }))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopAreaBreakdown2d {
    pub handle: String,
    pub role: String,
    pub area_m2: f64,
    pub perimeter_m: f64,
    pub centroid_m: Pt2,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClosedAreaAndPerimeterReport2d {
    pub gross_area_m2: f64,
    pub holes_area_m2: f64,
    pub net_area_m2: f64,
    pub outer_perimeter_m: f64,
    pub total_perimeter_with_holes_m: f64,
    pub centroid_m: Pt2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed_volume_m3: Option<f64>,
    pub per_entity_breakdown: Vec<LoopAreaBreakdown2d>,
}

/// Computes net enclosed area, island subtractions, perimeters, centroid, and optional volume (`#72`).
pub fn measure_closed_area_and_perimeter_2d(
    outer: &[(String, Curve2d)],
    holes: &[(String, Curve2d)],
    thickness_m: Option<f64>,
) -> Result<ClosedAreaAndPerimeterReport2d, GeometryError> {
    if outer.is_empty() {
        return Err(GeometryError::InvalidMeasurement(
            "outer loop list cannot be empty".into(),
        ));
    }
    if let Some(t) = thickness_m {
        if !t.is_finite() || t <= 0.0 {
            return Err(GeometryError::InvalidMeasurement(
                "thickness_m_for_volume must be finite and > 0".into(),
            ));
        }
    }

    let origin = pick_curve_origin(&outer[0].1);
    let mut gross_area = 0.0;
    let mut outer_perim = 0.0;
    let mut mx_sum = 0.0;
    let mut my_sum = 0.0;
    let mut breakdown = Vec::with_capacity(outer.len() + holes.len());
    let mut outer_samples = Vec::with_capacity(outer.len());

    for (h, c) in outer {
        let m = integrate_closed_curve_moments(c, origin)?;
        let cen = Pt2 {
            x: origin.x + m.my_raw / m.area_signed,
            y: origin.y + m.mx_raw / m.area_signed,
        };
        gross_area += m.area_signed;
        outer_perim += m.perimeter;
        mx_sum += m.mx_raw;
        my_sum += m.my_raw;
        outer_samples.push(m.poly_samples);
        breakdown.push(LoopAreaBreakdown2d {
            handle: h.clone(),
            role: "outer".into(),
            area_m2: m.area_signed,
            perimeter_m: m.perimeter,
            centroid_m: cen,
        });
    }

    let mut holes_area = 0.0;
    let mut holes_perim = 0.0;
    for (h, c) in holes {
        let m = integrate_closed_curve_moments(c, origin)?;
        let cen = Pt2 {
            x: origin.x + m.my_raw / m.area_signed,
            y: origin.y + m.mx_raw / m.area_signed,
        };
        if !outer_samples
            .iter()
            .any(|poly| point_in_polygon_2d(cen, poly, 1e-6))
        {
            return Err(GeometryError::InvalidMeasurement(format!(
                "inner hole '{h}' centroid lies outside outer loop(s)"
            )));
        }
        holes_area += m.area_signed;
        holes_perim += m.perimeter;
        mx_sum -= m.mx_raw;
        my_sum -= m.my_raw;
        breakdown.push(LoopAreaBreakdown2d {
            handle: h.clone(),
            role: "hole".into(),
            area_m2: m.area_signed,
            perimeter_m: m.perimeter,
            centroid_m: cen,
        });
    }

    let net_area = gross_area - holes_area;
    if net_area <= 1e-12 {
        return Err(GeometryError::InvalidMeasurement(
            "holes area meets or exceeds outer gross area".into(),
        ));
    }

    let centroid = Pt2 {
        x: origin.x + my_sum / net_area,
        y: origin.y + mx_sum / net_area,
    };

    Ok(ClosedAreaAndPerimeterReport2d {
        gross_area_m2: gross_area,
        holes_area_m2: holes_area,
        net_area_m2: net_area,
        outer_perimeter_m: outer_perim,
        total_perimeter_with_holes_m: outer_perim + holes_perim,
        centroid_m: centroid,
        computed_volume_m3: thickness_m.map(|t| net_area * t),
        per_entity_breakdown: breakdown,
    })
}

fn closest_point_on_atomic(seg: &AtomicSeg, p: Pt2) -> Pt2 {
    match seg {
        AtomicSeg::Line {
            p0,
            p1,
            extend_start,
            extend_end,
        } => {
            let abx = p1.x - p0.x;
            let aby = p1.y - p0.y;
            let len2 = abx * abx + aby * aby;
            if len2 <= 1e-18 {
                return *p0;
            }
            let mut t = ((p.x - p0.x) * abx + (p.y - p0.y) * aby) / len2;
            if !*extend_start && t < 0.0 {
                t = 0.0;
            }
            if !*extend_end && t > 1.0 {
                t = 1.0;
            }
            Pt2 {
                x: p0.x + t * abx,
                y: p0.y + t * aby,
            }
        }
        AtomicSeg::Circle {
            center,
            radius,
            start_rad,
            end_rad,
            is_full,
        } => {
            let dx = p.x - center.x;
            let dy = p.y - center.y;
            let ang = dy.atan2(dx);
            if *is_full {
                let d = dx.hypot(dy);
                if d <= 1e-15 {
                    return Pt2 {
                        x: center.x + radius,
                        y: center.y,
                    };
                }
                return Pt2 {
                    x: center.x + radius * (dx / d),
                    y: center.y + radius * (dy / d),
                };
            }
            if dx.hypot(dy) > 1e-15 && angle_in_ccw_arc(ang, *start_rad, *end_rad, 1e-9) {
                return Pt2 {
                    x: center.x + radius * ang.cos(),
                    y: center.y + radius * ang.sin(),
                };
            }
            let p0 = Pt2 {
                x: center.x + radius * start_rad.cos(),
                y: center.y + radius * start_rad.sin(),
            };
            let p1 = Pt2 {
                x: center.x + radius * end_rad.cos(),
                y: center.y + radius * end_rad.sin(),
            };
            if p.dist(p0) <= p.dist(p1) {
                p0
            } else {
                p1
            }
        }
    }
}

/// Computes the nearest point on any 2D curve from point `p` (`#73`).
pub fn closest_point_on_curve_2d(curve: &Curve2d, p: Pt2) -> Result<Pt2, GeometryError> {
    let segs = decompose_curve_for_intersection(curve, false);
    if segs.is_empty() {
        return Err(GeometryError::InvalidMeasurement(
            "curve contains no measurable segments".into(),
        ));
    }
    let mut best = closest_point_on_atomic(&segs[0], p);
    let mut best_d = p.dist(best);
    for seg in segs.iter().skip(1) {
        let cand = closest_point_on_atomic(seg, p);
        let d = p.dist(cand);
        if d < best_d {
            best_d = d;
            best = cand;
        }
    }
    Ok(best)
}

fn seg_candidate_points(seg: &AtomicSeg) -> Vec<Pt2> {
    match seg {
        AtomicSeg::Line { p0, p1, .. } => vec![*p0, *p1],
        AtomicSeg::Circle {
            center,
            radius,
            start_rad,
            end_rad,
            is_full,
        } => {
            if *is_full {
                vec![Pt2 {
                    x: center.x + radius,
                    y: center.y,
                }]
            } else {
                let sweep = arc_sweep_ccw(*start_rad, *end_rad);
                let mid = *start_rad + 0.5 * sweep;
                vec![
                    Pt2 {
                        x: center.x + radius * start_rad.cos(),
                        y: center.y + radius * start_rad.sin(),
                    },
                    Pt2 {
                        x: center.x + radius * mid.cos(),
                        y: center.y + radius * mid.sin(),
                    },
                    Pt2 {
                        x: center.x + radius * end_rad.cos(),
                        y: center.y + radius * end_rad.sin(),
                    },
                ]
            }
        }
    }
}

fn closest_pair_atomic_segs(sa: &AtomicSeg, sb: &AtomicSeg) -> (Pt2, Pt2) {
    let mut best_a = seg_candidate_points(sa)[0];
    let mut best_b = closest_point_on_atomic(sb, best_a);
    let mut best_d = best_a.dist(best_b);

    let mut consider = |pa: Pt2, pb: Pt2| {
        let d = pa.dist(pb);
        if d < best_d {
            best_d = d;
            best_a = pa;
            best_b = pb;
        }
    };

    for pt in seg_candidate_points(sa) {
        consider(pt, closest_point_on_atomic(sb, pt));
    }
    for pt in seg_candidate_points(sb) {
        consider(closest_point_on_atomic(sa, pt), pt);
    }

    match (sa, sb) {
        (AtomicSeg::Line { .. }, AtomicSeg::Circle { center, .. }) => {
            let pa = closest_point_on_atomic(sa, *center);
            let pb = closest_point_on_atomic(sb, pa);
            consider(pa, pb);
        }
        (AtomicSeg::Circle { center, .. }, AtomicSeg::Line { .. }) => {
            let pb = closest_point_on_atomic(sb, *center);
            let pa = closest_point_on_atomic(sa, pb);
            consider(pa, pb);
        }
        (
            AtomicSeg::Circle {
                center: ca,
                radius: ra,
                start_rad: saa,
                end_rad: eaa,
                is_full: fa,
            },
            AtomicSeg::Circle {
                center: cb,
                radius: rb,
                start_rad: sab,
                end_rad: eab,
                is_full: fb,
            },
        ) => {
            let dx = cb.x - ca.x;
            let dy = cb.y - ca.y;
            let d = dx.hypot(dy);
            if d > 1e-12 {
                let ang_ab = dy.atan2(dx);
                let ang_ba = (-dy).atan2(-dx);
                // Check all 4 radial line-of-centers candidates (exterior & nested configurations)
                for (aa, ab) in [
                    (ang_ab, ang_ba),
                    (ang_ab, ang_ab),
                    (ang_ba, ang_ba),
                    (ang_ba, ang_ab),
                ] {
                    let ok_a = *fa || angle_in_ccw_arc(aa, *saa, *eaa, 1e-9);
                    let ok_b = *fb || angle_in_ccw_arc(ab, *sab, *eab, 1e-9);
                    if ok_a && ok_b {
                        let pa = Pt2 {
                            x: ca.x + ra * aa.cos(),
                            y: ca.y + ra * aa.sin(),
                        };
                        let pb = Pt2 {
                            x: cb.x + rb * ab.cos(),
                            y: cb.y + rb * ab.sin(),
                        };
                        consider(pa, pb);
                    }
                }
            }
        }
        _ => {}
    }

    (best_a, best_b)
}

/// Computes witness points `(witness_a, witness_b, entities_intersect)` for minimum 2D curve clearance (`#73`).
pub fn closest_points_between_curves_2d(
    a: &Curve2d,
    b: &Curve2d,
) -> Result<(Pt2, Pt2, bool), GeometryError> {
    let hits = compute_curve_intersections_2d(a, b, ExtendMode::None, 1e-9)?;
    if let Some(first) = hits.first() {
        return Ok((first.point, first.point, true));
    }
    let segs_a = decompose_curve_for_intersection(a, false);
    let segs_b = decompose_curve_for_intersection(b, false);
    if segs_a.is_empty() || segs_b.is_empty() {
        return Err(GeometryError::InvalidMeasurement(
            "curve contains no measurable segments".into(),
        ));
    }
    let mut best = closest_pair_atomic_segs(&segs_a[0], &segs_b[0]);
    let mut best_d = best.0.dist(best.1);
    for sa in &segs_a {
        for sb in &segs_b {
            let cand = closest_pair_atomic_segs(sa, sb);
            let d = cand.0.dist(cand.1);
            if d < best_d {
                best_d = d;
                best = cand;
            }
        }
    }
    Ok((best.0, best.1, best_d <= 1e-9))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistanceMeasurement2d {
    pub distance_2d_m: f64,
    pub delta_x_m: f64,
    pub delta_y_m: f64,
    pub angle_in_xy_deg: f64,
    pub witness_point_a_m: Pt2,
    pub witness_point_b_m: Pt2,
    pub entities_intersect: bool,
}

/// Computes point-to-point, point-to-curve, or curve-to-curve distance metrics (`#73`).
pub fn measure_distance_2d(
    p1: Option<Pt2>,
    p2: Option<Pt2>,
    curve_a: Option<&Curve2d>,
    curve_b: Option<&Curve2d>,
) -> Result<DistanceMeasurement2d, GeometryError> {
    let (wa, wb, intersects) = match (p1, p2, curve_a, curve_b) {
        (Some(a), Some(b), None, None) => (a, b, a.dist(b) <= 1e-9),
        (Some(a), None, Some(ca), None) => {
            let proj = closest_point_on_curve_2d(ca, a)?;
            (a, proj, a.dist(proj) <= 1e-9)
        }
        (None, None, Some(ca), Some(cb)) => closest_points_between_curves_2d(ca, cb)?,
        _ => {
            return Err(GeometryError::InvalidMeasurement(
                "measure_distance requires (p1, p2), (p1, handle_a), or (handle_a, handle_b)"
                    .into(),
            ))
        }
    };
    let dx = wb.x - wa.x;
    let dy = wb.y - wa.y;
    let dist = dx.hypot(dy);
    let ang = if dist <= 1e-12 {
        0.0
    } else {
        dy.atan2(dx).to_degrees().rem_euclid(360.0)
    };
    Ok(DistanceMeasurement2d {
        distance_2d_m: dist,
        delta_x_m: dx,
        delta_y_m: dy,
        angle_in_xy_deg: ang,
        witness_point_a_m: wa,
        witness_point_b_m: wb,
        entities_intersect: intersects,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AngleAndCurvatureReport2d {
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
    pub intersection_point_m: Option<Pt2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center_m: Option<Pt2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chord_length_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc_length_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sagitta_m: Option<f64>,
}

fn extract_segment_or_curve(
    curve: &Curve2d,
    seg_idx: Option<usize>,
) -> Result<Curve2d, GeometryError> {
    if let Curve2d::LwPolyline { vertices, closed } = curve {
        if let Some(idx) = seg_idx {
            let n = vertices.len();
            let count = if *closed { n } else { n.saturating_sub(1) };
            if idx >= count {
                return Err(GeometryError::InvalidMeasurement(format!(
                    "polyline segment index {idx} out of range (count={count})"
                )));
            }
            let v0 = vertices[idx];
            let v1 = vertices[(idx + 1) % n];
            let p0 = Pt2 { x: v0.x, y: v0.y };
            let p1 = Pt2 { x: v1.x, y: v1.y };
            if let Some((center, radius, sa, ea)) = bulge_segment_to_arc(v0, v1) {
                return Ok(Curve2d::Arc {
                    center,
                    radius,
                    start_angle_rad: sa,
                    end_angle_rad: ea,
                });
            }
            return Ok(Curve2d::Line { start: p0, end: p1 });
        }
        if vertices.len() >= 2 {
            let v0 = vertices[0];
            let v1 = vertices[1];
            if let Some((center, radius, sa, ea)) = bulge_segment_to_arc(v0, v1) {
                return Ok(Curve2d::Arc {
                    center,
                    radius,
                    start_angle_rad: sa,
                    end_angle_rad: ea,
                });
            }
            return Ok(Curve2d::Line {
                start: Pt2 { x: v0.x, y: v0.y },
                end: Pt2 { x: v1.x, y: v1.y },
            });
        }
    }
    Ok(curve.clone())
}

fn extract_line_ray(curve: &Curve2d) -> Result<(Pt2, Pt2), GeometryError> {
    match curve {
        Curve2d::Line { start, end } => {
            let d = Pt2 {
                x: end.x - start.x,
                y: end.y - start.y,
            };
            let len = d.norm();
            if len <= 1e-12 {
                return Err(GeometryError::InvalidMeasurement(
                    "zero-length line has undefined direction".into(),
                ));
            }
            Ok((
                *start,
                Pt2 {
                    x: d.x / len,
                    y: d.y / len,
                },
            ))
        }
        Curve2d::Ray { base, dir } | Curve2d::XLine { base, dir } => {
            let len = dir.norm();
            if len <= 1e-12 {
                return Err(GeometryError::InvalidMeasurement(
                    "zero direction vector".into(),
                ));
            }
            Ok((
                *base,
                Pt2 {
                    x: dir.x / len,
                    y: dir.y / len,
                },
            ))
        }
        _ => Err(GeometryError::InvalidMeasurement(
            "expected LINE, RAY, XLINE, or polyline segment for angle calculation".into(),
        )),
    }
}

/// Measures angle/parallelism/perpendicularity between two lines/segments and arc/circle curvature (`#74`).
pub fn measure_angle_and_curvature_2d(
    curve_a: &Curve2d,
    seg_a: Option<usize>,
    curve_b: Option<&Curve2d>,
    seg_b: Option<usize>,
    angular_tol_deg: f64,
) -> Result<AngleAndCurvatureReport2d, GeometryError> {
    if !angular_tol_deg.is_finite() || angular_tol_deg <= 0.0 {
        return Err(GeometryError::InvalidMeasurement(
            "angular_tol_deg must be finite and > 0".into(),
        ));
    }
    let ca = extract_segment_or_curve(curve_a, seg_a)?;
    let mut rep = AngleAndCurvatureReport2d {
        acute_angle_deg: None,
        obtuse_angle_deg: None,
        ccw_angle_deg: None,
        is_parallel: None,
        is_perpendicular: None,
        intersection_point_m: None,
        radius_m: None,
        diameter_m: None,
        center_m: None,
        sweep_angle_deg: None,
        chord_length_m: None,
        arc_length_m: None,
        sagitta_m: None,
    };

    match &ca {
        Curve2d::Circle { center, radius } => {
            if !radius.is_finite() || *radius <= 0.0 {
                return Err(GeometryError::InvalidMeasurement(
                    "invalid circle radius".into(),
                ));
            }
            rep.radius_m = Some(*radius);
            rep.diameter_m = Some(2.0 * radius);
            rep.center_m = Some(*center);
            rep.sweep_angle_deg = Some(360.0);
            rep.chord_length_m = Some(0.0);
            rep.arc_length_m = Some(TAU * radius);
            rep.sagitta_m = Some(2.0 * radius);
        }
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => {
            if !radius.is_finite() || *radius <= 0.0 {
                return Err(GeometryError::InvalidMeasurement(
                    "invalid arc radius".into(),
                ));
            }
            let sweep = arc_sweep_ccw(*start_angle_rad, *end_angle_rad);
            let p0 = Pt2 {
                x: center.x + radius * start_angle_rad.cos(),
                y: center.y + radius * start_angle_rad.sin(),
            };
            let p1 = Pt2 {
                x: center.x + radius * end_angle_rad.cos(),
                y: center.y + radius * end_angle_rad.sin(),
            };
            rep.radius_m = Some(*radius);
            rep.diameter_m = Some(2.0 * radius);
            rep.center_m = Some(*center);
            rep.sweep_angle_deg = Some(sweep.to_degrees());
            rep.chord_length_m = Some(p0.dist(p1));
            rep.arc_length_m = Some(radius * sweep);
            rep.sagitta_m = Some(radius * (1.0 - (0.5 * sweep).cos()));
        }
        _ => {}
    }

    if let Some(cb_raw) = curve_b {
        let cb = extract_segment_or_curve(cb_raw, seg_b)?;
        let (pa, da) = extract_line_ray(&ca)?;
        let (pb, db) = extract_line_ray(&cb)?;
        let dot = da.dot(db).clamp(-1.0, 1.0);
        let acute = dot.abs().acos().to_degrees();
        let obtuse = 180.0 - acute;
        let ang_a = da.y.atan2(da.x);
        let ang_b = db.y.atan2(db.x);
        let ccw = (ang_b - ang_a).to_degrees().rem_euclid(360.0);
        let denom = da.cross(db);
        let is_par = acute <= angular_tol_deg;
        let is_perp = (90.0 - acute).abs() <= angular_tol_deg;
        let inter = if denom.abs() > 1e-12 && !is_par {
            let diff = pb.sub(pa);
            let t = diff.cross(db) / denom;
            Some(Pt2 {
                x: pa.x + t * da.x,
                y: pa.y + t * da.y,
            })
        } else {
            None
        };
        rep.acute_angle_deg = Some(acute);
        rep.obtuse_angle_deg = Some(obtuse);
        rep.ccw_angle_deg = Some(ccw);
        rep.is_parallel = Some(is_par);
        rep.is_perpendicular = Some(is_perp);
        rep.intersection_point_m = inter;
    }

    Ok(rep)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionProperties2d {
    pub area_m2: f64,
    pub perimeter_m: f64,
    pub centroid_x_m: f64,
    pub centroid_y_m: f64,
    pub ixx_centroid_m4: f64,
    pub iyy_centroid_m4: f64,
    pub ixy_centroid_m4: f64,
    pub polar_jz_m4: f64,
    pub i_principal_max_m4: f64,
    pub i_principal_min_m4: f64,
    pub principal_angle_deg: f64,
    pub rx_m: f64,
    pub ry_m: f64,
    pub wx_min_m3: f64,
    pub wy_min_m3: f64,
}

/// Computes exact 2D cross-section properties ($A, P, \bar{x}, \bar{y}, I_{xx}, I_{yy}, I_{xy}, I_1, I_2, r_x, r_y, W_{el}, \alpha_p$) (`#75`).
pub fn compute_section_properties_2d(
    outer: &Curve2d,
    voids: &[Curve2d],
) -> Result<SectionProperties2d, GeometryError> {
    let origin = pick_curve_origin(outer);
    let outer_m = integrate_closed_curve_moments(outer, origin)?;

    let mut area = outer_m.area_signed;
    let mut perim = outer_m.perimeter;
    let mut mx = outer_m.mx_raw;
    let mut my = outer_m.my_raw;
    let mut ixx0 = outer_m.ixx_raw;
    let mut iyy0 = outer_m.iyy_raw;
    let mut ixy0 = outer_m.ixy_raw;

    for (idx, v) in voids.iter().enumerate() {
        let vm = integrate_closed_curve_moments(v, origin)?;
        let vc = Pt2 {
            x: origin.x + vm.my_raw / vm.area_signed,
            y: origin.y + vm.mx_raw / vm.area_signed,
        };
        if !point_in_polygon_2d(vc, &outer_m.poly_samples, 1e-6) {
            return Err(GeometryError::InvalidMeasurement(format!(
                "inner void index {idx} lies outside the outer section boundary"
            )));
        }
        area -= vm.area_signed;
        perim += vm.perimeter;
        mx -= vm.mx_raw;
        my -= vm.my_raw;
        ixx0 -= vm.ixx_raw;
        iyy0 -= vm.iyy_raw;
        ixy0 -= vm.ixy_raw;
    }

    if area <= 1e-12 {
        return Err(GeometryError::InvalidMeasurement(
            "net cross-section area must be positive".into(),
        ));
    }

    let dx_c = my / area;
    let dy_c = mx / area;
    let cx = origin.x + dx_c;
    let cy = origin.y + dy_c;

    let ixx = (ixx0 - area * dy_c * dy_c).max(0.0);
    let iyy = (iyy0 - area * dx_c * dx_c).max(0.0);
    let ixy = ixy0 - area * dx_c * dy_c;
    let jz = ixx + iyy;

    let i_avg = 0.5 * (ixx + iyy);
    let delta = ((0.5 * (ixx - iyy)).powi(2) + ixy * ixy).sqrt();
    let i1 = i_avg + delta;
    let i2 = (i_avg - delta).max(0.0);
    let principal_deg = if delta <= 1e-14 {
        0.0
    } else {
        (0.5 * (-2.0 * ixy).atan2(ixx - iyy)).to_degrees()
    };

    let rx = (ixx / area).sqrt();
    let ry = (iyy / area).sqrt();
    let y_ext = (outer_m.max_y - cy).abs().max((outer_m.min_y - cy).abs());
    let x_ext = (outer_m.max_x - cx).abs().max((outer_m.min_x - cx).abs());
    let wx_min = if y_ext > 1e-12 { ixx / y_ext } else { 0.0 };
    let wy_min = if x_ext > 1e-12 { iyy / x_ext } else { 0.0 };

    Ok(SectionProperties2d {
        area_m2: area,
        perimeter_m: perim,
        centroid_x_m: cx,
        centroid_y_m: cy,
        ixx_centroid_m4: ixx,
        iyy_centroid_m4: iyy,
        ixy_centroid_m4: ixy,
        polar_jz_m4: jz,
        i_principal_max_m4: i1,
        i_principal_min_m4: i2,
        principal_angle_deg: principal_deg,
        rx_m: rx,
        ry_m: ry,
        wx_min_m3: wx_min,
        wy_min_m3: wy_min,
    })
}
