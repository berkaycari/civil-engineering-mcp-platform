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
pub mod line;
pub mod point;
pub mod polyline;
pub mod tolerance;
pub mod vector;

pub use arc::Arc2;
pub use bbox::BoundingBox2;
pub use circle::Circle2;
pub use entity::{EntityMetadata, GeometryEntity, GeometryModel, GeometryPrimitive};
pub use error::GeometryError;
pub use line::LineSegment2;
pub use point::Point2;
pub use polyline::{DirectedArc2, Polyline2, PolylineSegment2, PolylineVertex2};
pub use tolerance::{normalize_angle, GeometricTolerance};
pub use vector::Vector2;
