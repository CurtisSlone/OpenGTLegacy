//! The transcendental functions the modern physics uses, from the pure-Rust `libm` (the same bits on every platform
//! and compiler, so a recording made on Windows replays the same on Linux). The rest of the step uses only +, -, *,
//! / and sqrt, which IEEE 754 rounds exactly everywhere; Rust never contracts a * b + c into a fused multiply-add on
//! its own.

/// `sin(x)`.
#[inline]
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

/// `cos(x)`.
#[inline]
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

/// `atan2(y, x)`.
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

/// `x^y`.
#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// `x^y` (the step's own calls: engine stop, wide damper).
#[inline]
pub fn powf(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// `e^x` (wall contact restitution).
#[inline]
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}

/// `acos(x)` (the camera's pitch limit).
#[inline]
pub fn acos(x: f64) -> f64 {
    libm::acos(x)
}

/// `x * x`.
#[inline]
pub fn sq(x: f64) -> f64 {
    x * x
}
