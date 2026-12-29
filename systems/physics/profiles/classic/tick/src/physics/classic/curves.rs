//! GT2's curve lookups on typed curves ("Tire curve
//! tables"). Each is the game's search and interpolation exactly (the C's u16 indices, 32-bit wrapping differences,
//! truncating division), on the curve's points instead of RAM.

use classic_core::math::div32;

use crate::components::spec::SlipPoint;
use classic_core::units::{Classic, Curve, Quantity};

/// Resident `80075C3C`: the s32 curve lookup (binary search down to 4 points, then a linear scan; clamped to the
/// end values; `(dy * (v - x0)) / dx` in 64 bits, truncating). `x` and `y` give point `i`'s coordinates; `n` >= 1.
pub fn lookup32(n: usize, x: impl Fn(usize) -> i32, y: impl Fn(usize) -> i32, v: i32) -> i32 {
    if x(0) >= v {
        return y(0);
    }
    let last = (n as u16).wrapping_sub(1);
    if v >= x(last as usize) {
        return y(last as usize);
    }
    let (mut lo, mut hi) = (0u16, last);
    while hi as i32 - lo as i32 >= 4 {
        let mid = ((hi as u32 + lo as u32) / 2) as u16;
        let xm = x(mid as usize);
        if v < xm {
            hi = mid;
        } else if v == xm {
            return y(mid as usize);
        } else {
            lo = mid;
        }
    }
    let mut i = lo;
    while i < hi {
        if v < x(i as usize) {
            break;
        }
        i += 1;
    }
    let k = i as usize;
    let (x0, y0) = (x(k - 1), y(k - 1));
    let d = y(k).wrapping_sub(y0);
    let p = d as i64 * v.wrapping_sub(x0) as i64;
    let e = x(k).wrapping_sub(x0) as i64;
    // a zero-width segment would divide by zero (GT2's __divdi3 traps); no built curve has one
    let q = if e == 0 { 0 } else { p.wrapping_div(e) };
    (q as i32).wrapping_add(y0)
}

/// [`lookup32`] over a typed curve whose coordinates are classic integers.
pub fn curve32<X: Quantity + Into32, Y: Copy + Into32>(c: &Curve<X, Y>, v: i32) -> i32 {
    lookup32(c.points.len(), |i| c.points[i].0.raw(), |i| c.points[i].1.raw(), v)
}

/// Ovl0 `8003D7F4`: the s16 curve lookup (linear search; clamped to the end values; `y0 + ((v - x0) * dy) / dx`
/// in 32 bits). The argument is taken as s16.
pub fn lookup16(n: usize, x: impl Fn(usize) -> i32, y: impl Fn(usize) -> i32, v: i32) -> i32 {
    let v = v as i16 as i32;
    let last = ((n as u32).wrapping_sub(1) & 0xFFFF) as usize;
    if x(0) >= v {
        return y(0);
    }
    if v >= x(last) {
        return y(last);
    }
    let mut k = 1usize;
    if last >= 2 {
        loop {
            if v < x(k) {
                break;
            }
            k += 1;
            if k == last {
                break;
            }
        }
    }
    let (x0, y0, x1, y1) = (x(k - 1), y(k - 1), x(k), y(k));
    y0.wrapping_add(div32(
        v.wrapping_sub(x0).wrapping_mul(y1.wrapping_sub(y0)),
        x1.wrapping_sub(x0),
    ))
}

/// [`lookup16`] over a typed curve (both coordinates s16 in GT2's table).
pub fn curve16<X: Quantity + Into32, Y: Copy + Into32>(c: &Curve<X, Y>, v: i32) -> i32 {
    lookup16(
        c.points.len(),
        |i| c.points[i].0.raw() as i16 as i32,
        |i| c.points[i].1.raw() as i16 as i32,
        v,
    )
}

/// Ovl0 `8003D8EC`: the slip table's two outputs (the longitudinal force factor and the lateral cap) at one slip
/// ratio, on the force curve's x axis; both results are s16. Returns (force, cap).
pub fn slip_pair(t: &[SlipPoint<Classic>], v: i32) -> (i16, i16) {
    let v = v as i16 as i32;
    let x = |i: usize| t[i].slip.0 as i16 as i32;
    let ya = |i: usize| t[i].force.0 as i16 as i32;
    let yb = |i: usize| t[i].lateral_cap.0 as i16 as i32;
    let last = ((t.len() as u32).wrapping_sub(1) & 0xFFFF) as usize;
    if x(0) >= v {
        return (ya(0) as i16, yb(0) as i16);
    }
    if v >= x(last) {
        return (ya(last) as i16, yb(last) as i16);
    }
    let mut k = 1usize;
    if last >= 2 {
        loop {
            if v < x(k) {
                break;
            }
            k += 1;
            if k >= last {
                break;
            }
        }
    }
    let (x0, x1) = (x(k - 1), x(k));
    let dx = x1.wrapping_sub(x0);
    let a = ya(k - 1).wrapping_add(div32(
        v.wrapping_sub(x0).wrapping_mul(ya(k).wrapping_sub(ya(k - 1))),
        dx,
    ));
    let b = yb(k - 1).wrapping_add(div32(
        v.wrapping_sub(x0).wrapping_mul(yb(k).wrapping_sub(yb(k - 1))),
        dx,
    ));
    (a as i16, b as i16)
}

/// A classic quantity's raw integer.
pub trait Into32 {
    fn raw(self) -> i32;
}

macro_rules! into32 {
    ($($t:ty),*) => {$(
        impl Into32 for $t {
            #[inline]
            fn raw(self) -> i32 {
                self.0 as i32
            }
        }
    )*};
}
into32!(
    classic_core::units::PhysLen,
    classic_core::units::SpeedQ12,
    classic_core::units::Ang4096,
    classic_core::units::Q12,
    classic_core::units::ForceQ4,
    classic_core::units::TorqueQ4,
    classic_core::units::EngineSpeedQ12
);

impl Into32 for i32 {
    #[inline]
    fn raw(self) -> i32 {
        self
    }
}

#[cfg(test)]
mod tests;
