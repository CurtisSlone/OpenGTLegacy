//! The course range past GT2's +-2,048 m.
//!
//! GT2 multiplies an s32 course-unit vector by an s16 4.12 matrix on the GTE in three parts (resident `8008211C`
//! with a translation, `800822BC` without): the low 12 bits (MVMVA sf=1, read from IR), bits 12 to 23 (sf=0, read
//! from MAC) and the top byte `v >> 24` (sf=0, read from IR, which saturates to s16), then adds `top << 12`.
//! For a unit row the top part passes 32,767 once the top bytes' length reaches 8 (2,048 m from the origin): the
//! product is clamped there and folds back. Within that range the clamp never acts.
//!
//! Wide math is the same product with the top part not clamped (what MAC holds). It is on per race: the race's
//! `wide_math` (`crate::World::race`), set at load from the built course. Every copy of the product calls
//! [`split_product_with`], so there is one formula. Within range the two are equal bit for bit.

#[inline]
fn sat16(x: i64) -> i64 {
    x.clamp(-0x8000, 0x7FFF)
}

/// The top part of the split product: `row . (v >> 24)` (MVMVA sf=0). GT2 reads it from IR (saturated to s16);
/// with wide math it is MAC's value (no clamp).
#[inline]
pub fn top_part_with(sum: i64, wide: bool) -> i64 {
    let s = sat16(sum);
    if s != sum && wide {
        return sum;
    }
    s
}

/// `t + m . v` as GT2's `8008211C` computes it (`m` rows of s16 4.12, `v` s32): the low 12 bits with sf=1 (IR,
/// saturated), the top byte through [`top_part_with`] times 4,096, the middle 12 bits from MAC (low 32 bits), 32-bit
/// wrap.
pub fn split_product_with(m: &[[i64; 3]; 3], v: [i32; 3], t: [i32; 3], wide: bool) -> [i32; 3] {
    let lo = v.map(|x| (x & 0xFFF) as i64);
    let mid = v.map(|x| ((x >> 12) & 0xFFF) as i64);
    let top = v.map(|x| (x >> 24) as i64);
    let dot = |r: &[i64; 3], x: &[i64; 3]| r[0] * x[0] + r[1] * x[1] + r[2] * x[2];
    std::array::from_fn(|i| {
        let a = sat16(dot(&m[i], &lo) >> 12);
        let b = top_part_with(dot(&m[i], &top), wide);
        let c = dot(&m[i], &mid) as i32 as i64;
        (a + (b << 12) + c + t[i] as i64) as i32
    })
}

/// What wide math changes in a product GT2's GTE sequence made:
/// `(top - IR's top) << 12` for row sums `sum` of the top part, 0 within range.
pub fn wide_correction_with(sum: i64, wide: bool) -> i32 {
    let s = sat16(sum);
    let w = top_part_with(sum, wide);
    ((w - s) << 12) as i32
}

#[cfg(test)]
mod tests;
