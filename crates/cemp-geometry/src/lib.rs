//! # CEMP Geometry Core
//!
//! Strongly typed, deterministic engineering geometry engine for civil and structural
//! engineering automation.
//!
//! ## Architecture Principles:
//! 1. **Unit-Aware:** Coordinates are bound to explicit physical dimensions using `cemp-units`.
//!    The canonical internal length unit is canonical SI meters (`LengthMeter`).
//! 2. **Library Independence:** Pure domain geometry. No dependency on DXF libraries, AutoCAD COM,
//!    or third-party CAD data formats.
//! 3. **Exact & Deterministic:** Strict rejection of non-finite floats, zero/negative radii,
//!    and degenerate geometries. Documented tolerance strategy avoiding raw float equality.

pub mod arc;
pub mod bbox;
pub mod circle;
pub mod entity;
pub mod error;
pub mod intersection;
pub mod line;
pub mod measurement;
pub mod point;
pub mod polyline;
pub mod spatial3d;
pub mod tolerance;
pub mod topology2d;
pub mod validation;
pub mod vector;

pub use arc::Arc2;
pub use bbox::BoundingBox2;
pub use circle::Circle2;
pub use entity::{EntityMetadata, GeometryEntity, GeometryModel, GeometryPrimitive};
pub use error::GeometryError;
pub use intersection::{
    arc_arc, circle_arc, circle_circle, line_arc, line_arc2, line_circle, line_line,
    IntersectionResult,
};
pub use line::LineSegment2;
pub use measurement::{area, closed_polyline_area, closed_polyline_area_with_tolerance, length};
pub use point::Point2;
pub use polyline::{DirectedArc2, Polyline2, PolylineSegment2, PolylineVertex2};
pub use spatial3d::{BoundingBox3, Point3, Vector3};
pub use tolerance::{normalize_angle, GeometricTolerance};
pub use topology2d::{
    curve_fence_intersections_2d, curve_in_polygon_2d, curve_in_window_2d,
    generate_revision_cloud_vertices_2d, point_in_polygon_2d, trace_closed_boundary_loops_2d,
    validate_boundaries_and_islands_2d, validate_simple_polygon_2d, BoundaryClosureValidation2d,
    BoundaryGapDiagnostic2d, BoundarySelfIntersectionDiagnostic2d, Curve2d, Pt2,
    TracedBoundaryLoop2d, Vertex2d,
};
pub use validation::{
    detect_gaps, validate_model, DiagnosticSeverity, ValidationDiagnostic, ValidationReport,
};
pub use vector::Vector2;
