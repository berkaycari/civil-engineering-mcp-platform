use thiserror::Error;

#[derive(Error, Debug, Clone, PartialEq)]
pub enum GeometryError {
    #[error("Non-finite coordinate value encountered: x={x}, y={y}")]
    NonFiniteCoordinate { x: f64, y: f64 },

    #[error("Non-finite numerical value encountered: {0}")]
    NonFiniteValue(f64),

    #[error("Degenerate line segment: length {length:.8} m is less than minimum tolerance {min_length:.8} m")]
    DegenerateLineSegment { length: f64, min_length: f64 },

    #[error("Invalid circle radius {radius:.8} m: {reason}")]
    InvalidRadius { radius: f64, reason: String },

    #[error("Degenerate arc sweep: start={start_angle:.6} rad, end={end_angle:.6} rad (sweep={sweep_angle:.6} rad below tolerance)")]
    DegenerateArcSweep {
        start_angle: f64,
        end_angle: f64,
        sweep_angle: f64,
    },

    #[error("Invalid bounding box: min ({min_x}, {min_y}) exceeds max ({max_x}, {max_y})")]
    InvalidBoundingBox {
        min_x: f64,
        max_x: f64,
        min_y: f64,
        max_y: f64,
    },

    #[error("Empty point set cannot form a bounding box")]
    EmptyBoundingBox,

    #[error("Zero vector cannot be normalized")]
    ZeroVectorNormalization,
}
