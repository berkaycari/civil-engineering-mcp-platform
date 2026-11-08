use cemp_units::LengthMeter;
use std::f64::consts::PI;

/// Documented geometric tolerance strategy for CEMP engineering geometry.
///
/// Civil and structural engineering drawings must balance numerical stability against
/// precision. Exact floating-point comparisons (`==`) are strictly avoided for coordinates
/// and computed lengths.
///
/// Default tolerances:
/// - Linear: $10^{-7}\text{ m}$ ($0.1\ \mu\text{m}$, sub-millimeter precision suitable for structural steel and civil layouts).
/// - Angular: $10^{-6}\text{ rad}$ ($\approx 0.000057^\circ$).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeometricTolerance {
    pub linear: LengthMeter,
    pub angular_rad: f64,
    pub relative: f64,
}

impl Default for GeometricTolerance {
    fn default() -> Self {
        Self {
            linear: LengthMeter::new(1e-7),
            angular_rad: 1e-6,
            relative: 1e-9,
        }
    }
}

impl GeometricTolerance {
    /// Validates a tolerance constructed through a legacy infallible API.
    pub fn validate(&self) -> Result<(), crate::error::GeometryError> {
        if !self.linear.value().is_finite()
            || self.linear.value() < 0.0
            || !self.angular_rad.is_finite()
            || self.angular_rad < 0.0
            || !self.relative.is_finite()
            || self.relative < 0.0
        {
            return Err(crate::error::GeometryError::InvalidTolerance);
        }
        Ok(())
    }

    pub fn new(linear: LengthMeter, angular_rad: f64) -> Self {
        Self {
            linear,
            angular_rad,
            relative: 1e-9,
        }
    }

    pub fn try_new(
        linear: LengthMeter,
        angular_rad: f64,
        relative: f64,
    ) -> Result<Self, crate::error::GeometryError> {
        if !linear.value().is_finite()
            || linear.value() < 0.0
            || !angular_rad.is_finite()
            || angular_rad < 0.0
            || !relative.is_finite()
            || relative < 0.0
        {
            return Err(crate::error::GeometryError::InvalidTolerance);
        }
        Ok(Self {
            linear,
            angular_rad,
            relative,
        })
    }

    pub fn comparison_epsilon(&self, magnitude: f64) -> f64 {
        self.linear.value() + self.relative * magnitude.abs().max(1.0)
    }

    /// Tolerance for a cross product or squared length, whose unit is m².
    pub fn squared_epsilon(&self, characteristic_length: f64) -> f64 {
        self.linear.value() * characteristic_length.abs()
            + self.relative * characteristic_length.abs().powi(2)
    }

    pub fn parameter_epsilon(&self, characteristic_length: f64) -> f64 {
        if characteristic_length.abs() <= self.linear.value() {
            1.0
        } else {
            self.linear.value() / characteristic_length.abs() + self.relative
        }
    }

    /// Checks if a linear length is effectively zero within the linear tolerance.
    pub fn is_zero_length(&self, len: LengthMeter) -> bool {
        len.value().abs() <= self.linear.value()
    }

    /// Checks if two floating point values are equal within linear tolerance.
    pub fn approx_eq(&self, a: f64, b: f64) -> bool {
        (a - b).abs() <= self.comparison_epsilon(a.abs().max(b.abs()))
    }

    /// Checks if two angles in radians are equivalent modulo $2\pi$ within angular tolerance.
    pub fn angles_equal(&self, a1: f64, a2: f64) -> bool {
        let diff = (normalize_angle(a1) - normalize_angle(a2)).abs();
        diff <= self.angular_rad || (2.0 * PI - diff).abs() <= self.angular_rad
    }

    /// Determines whether test_angle falls within the counterclockwise sweep from start_angle to end_angle.
    pub fn is_angle_in_ccw_sweep(&self, test_angle: f64, start_angle: f64, end_angle: f64) -> bool {
        let theta = normalize_angle(test_angle);
        let s = normalize_angle(start_angle);
        let e = normalize_angle(end_angle);

        if self.angles_equal(theta, s) || self.angles_equal(theta, e) {
            return true;
        }

        if s < e {
            theta >= s && theta <= e
        } else {
            // Sweeps across 0 radians
            theta >= s || theta <= e
        }
    }
}

/// Normalizes an angle in radians into the half-open interval $[0, 2\pi)$.
pub fn normalize_angle(angle_rad: f64) -> f64 {
    let two_pi = 2.0 * PI;
    let rem = angle_rad % two_pi;
    if rem < 0.0 {
        rem + two_pi
    } else {
        rem
    }
}
