//! GT2's integer math helpers with their exact results.
//!
//! Pure functions: the classic physics calls them, so the rounding is written once. Each gives the result the
//! game's function gives for every input the game makes. Where a result at other inputs is a choice (a shift
//! count outside 0..31, a division by zero in a 64-bit divide), the function's doc says so. In particular:
//!
//! * 32-bit shifts take the count modulo 32 and 64-bit shifts modulo 64 (as the R3000A's `sllv`/`srlv`/`srav`
//!   do for 32 bits).
//! * Integer division follows the R3000A: `x / 0` is `-1` for `x >= 0` and `1` for `x < 0`, `MIN / -1` is `MIN`
//!   ([`div32`], [`div64`]). libgcc's `__divdi3` on the disc is different at zero: it executes a `break`;
//!   [`divdi3`] returns `None` there.
//! * Everything else wraps (two's complement), as the MIPS `addu`/`subu`/`mult` low word does.
//!
//! Every helper gives the game function's address in its doc. No helper here reads the game's tables or memory.

// ---------------------------------------------------------------------------------------------------------
// Division

/// 32-bit signed division with the R3000A's results: `a / 0` is `-1`
/// (`a >= 0`) or `1`; `i32::MIN / -1` is `i32::MIN`; otherwise truncating toward zero.
#[inline]
pub fn div32(a: i32, b: i32) -> i32 {
    if b == 0 {
        if a >= 0 { -1 } else { 1 }
    } else {
        a.wrapping_div(b)
    }
}

/// 64-bit signed division: the same rules as [`div32`] in 64 bits.
#[inline]
pub fn div64(a: i64, b: i64) -> i64 {
    if b == 0 {
        if a >= 0 { -1 } else { 1 }
    } else {
        a.wrapping_div(b)
    }
}

/// libgcc `__divdi3` (resident `80085F94`, GNU code linked into the game): signed 64-bit division truncating
/// toward zero; `i64::MIN / -1` wraps to `i64::MIN` (its unsigned path). `None` for a zero divisor: the code
/// divides by zero on purpose and reaches a `break` (on the console the exception handler). The physics path
/// never passes zero (the curve lookup's zero-width segment check comes first).
#[inline]
pub fn divdi3(a: i64, b: i64) -> Option<i64> {
    (b != 0).then(|| a.wrapping_div(b))
}

// ---------------------------------------------------------------------------------------------------------
// Multipliers

/// `8007587C` `mul12_32(a, b)`: `(a*b + ((a^b) < 0 ? 4095 : 0)) >> 12` in 32 bits. The product wraps in 32 bits
/// first; the bias keys on the operands' signs, not the product's, so it rounds toward zero only while the product
/// fits (and a wrapped product rounds the wrong way).
#[inline]
pub fn mul12_32(a: i32, b: i32) -> i32 {
    a.wrapping_mul(b).wrapping_add(((a ^ b) >> 31) & 4095) >> 12
}

/// `8007589C` `mul16_32(a, b)`: [`mul12_32`] with 65535 and `>> 16`.
#[inline]
pub fn mul16_32(a: i32, b: i32) -> i32 {
    a.wrapping_mul(b).wrapping_add(((a ^ b) >> 31) & 65535) >> 16
}

/// `800758DC` `mulsh_32(a, b, s)`: [`mul12_32`] with the shift `s + 12` (count mod 32): `(a*b + bias) >> sh` with
/// `bias = (a^b) < 0 ? 2^sh - 1 : 0` (`~(-1 << sh)`), all in 32 bits.
#[inline]
pub fn mulsh_32(a: i32, b: i32, s: i32) -> i32 {
    let sh = s.wrapping_add(12) as u32;
    let mask = !(-1i32).wrapping_shl(sh);
    a.wrapping_mul(b).wrapping_add(((a ^ b) >> 31) & mask).wrapping_shr(sh)
}

/// `8007596C` `Q12mul(a, b)` (hand-written assembly): the 64-bit product divided by 4096, truncating toward zero,
/// low 32 bits. The code: `(lo >> 12 | hi << 20) + (((lo & 0xFFF) + bias) >> 12)` with `bias = 0xFFF` when the
/// operand signs differ: the floor, plus one when the product is negative and not a multiple of 4096.
#[inline]
pub fn q12_mul(a: i32, b: i32) -> i32 {
    let p = a as i64 * b as i64;
    let lo = p as u32;
    let bias = (((a ^ b) >> 31) & 0xFFF) as u32;
    (((p >> 12) as u32 & 0xFFF0_0000) | (lo >> 12)).wrapping_add(((lo & 0xFFF) + bias) >> 12) as i32
}

/// `800759A4` `Q16mul(a, b)` (hand-written assembly): [`q12_mul`] with 16 bits: `(s64)a*b / 65536` truncating
/// toward zero, low 32 bits.
#[inline]
pub fn q16_mul(a: i32, b: i32) -> i32 {
    let p = a as i64 * b as i64;
    let lo = p as u32;
    let bias = (((a ^ b) >> 31) & 0xFFFF) as u32;
    (((p >> 16) as u32 & 0xFFFF_0000) | (lo >> 16)).wrapping_add(((lo & 0xFFFF) + bias) >> 16) as i32
}

/// The shared body of `80075A14` / `80075A64`: the 64-bit product divided by `2^sh` toward zero, built from the
/// 32-bit halves with 32-bit shifts (counts mod 32): `(lo >> sh | hi << (32 - sh)) + (((lo & m) + bias) >> sh)`,
/// `m = ~(-1 << sh)`, `bias = (a^b) < 0 ? m : 0`. Exact truncation for `sh` in 1..=31; `sh = 0` gives `lo | hi`
/// (the code's shifts by 32 are shifts by 0).
#[inline]
fn mulsh_parts(a: i32, b: i32, sh: u32, hi_sh: u32) -> i32 {
    let p = a as i64 * b as i64;
    let (lo, hi) = (p as u32, (p as u64 >> 32) as u32);
    let mask = !(u32::MAX.wrapping_shl(sh));
    let bias = (((a ^ b) >> 31) as u32) & mask;
    ((lo.wrapping_shr(sh)) | hi.wrapping_shl(hi_sh)).wrapping_add((lo & mask).wrapping_add(bias).wrapping_shr(sh))
        as i32
}

/// `80075A14` `mulsh12(a, b, s)` (hand-written assembly): `(s64)a*b / 2^(s+12)` truncating toward zero, low 32
/// bits, for `s` in -11..=19 (the game passes -4, -3, 0). Outside that, the 32-bit shift counts wrap mod 32
/// (`hi << (20 - s)`).
#[inline]
pub fn mulsh12(a: i32, b: i32, s: i32) -> i32 {
    mulsh_parts(a, b, s.wrapping_add(12) as u32, 20i32.wrapping_sub(s) as u32)
}

/// `80075A64` `mulsh16(a, b, s)` (hand-written assembly): `(s64)a*b / 2^(s+16)` truncating toward zero, low 32
/// bits, for `s` in -15..=15 (the game passes 7). Outside, as [`mulsh12`] (`hi << (16 - s)`).
#[inline]
pub fn mulsh16(a: i32, b: i32, s: i32) -> i32 {
    mulsh_parts(a, b, s.wrapping_add(16) as u32, 16i32.wrapping_sub(s) as u32)
}

/// `80075B04` `(s32)(((s64)a*b) >> 12)`: floor (rounds toward minus infinity), low 32 bits.
#[inline]
pub fn mul12_floor(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) as u64 >> 12) as i32
}

/// `80075B24` `(s32)(((s64)a*b) >> 16)`: floor, low 32 bits.
#[inline]
pub fn mul16_floor(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) as u64 >> 16) as i32
}

/// `80075B64` `((s64)a*b) >> (s + 12)` as s64 (floor; the count is taken mod 64, `s + 12` as an unsigned 32-bit
/// value). Returns 64 bits (`v0:v1` on the PS1).
#[inline]
pub fn mulsh_floor64(a: i32, b: i32, s: i32) -> i64 {
    (a as i64 * b as i64).wrapping_shr(s.wrapping_add(12) as u32)
}

/// `80075DA0` `div_shift(a, b, s)`: `(((s64)a) << (s + 12)) / (s64)b`, low 32 bits. The shift is 64-bit (count mod
/// 64), the division [`div64`] (truncating; `b = 0` gives -1 or 1, see the module notes; on the PS1 the code calls
/// `__divdi3`, which breaks there). With `s = 0`: the Q12 quotient `a / b`.
#[inline]
pub fn div_shift(a: i32, b: i32, s: i32) -> i32 {
    div64((a as i64).wrapping_shl(s.wrapping_add(12) as u32), b as i64) as i32
}

/// `80075E08` `wsum(a, b, c, d, s)`: `r = (s64)a*b + (s64)c*d` (wrapping in 64 bits), plus `2^(s+12) - 1` when
/// negative (the mask built in 32 bits: `~(-1 << sh)`, count mod 32, then zero-extended), then `>> (s+12)`
/// arithmetic (count mod 64): rounds toward zero. Returns 64 bits.
#[inline]
pub fn wsum(a: i32, b: i32, c: i32, d: i32, s: i32) -> i64 {
    let r = (c as i64 * d as i64).wrapping_add(a as i64 * b as i64);
    let sh = s.wrapping_add(12) as u32;
    let mask = (!(-1i32).wrapping_shl(sh)) as u32 as i64;
    r.wrapping_add((r >> 63) & mask).wrapping_shr(sh)
}

// ---------------------------------------------------------------------------------------------------------
// Square root, atan, sin/cos

/// The GTE's leading-bit count (LZCR after writing LZCS = `v`): the number of leading bits equal to the sign
/// bit, 1..=32 (32 for 0 and for -1).
#[inline]
pub fn lzcr(v: u32) -> u32 {
    if (v as i32) < 0 {
        (!v).leading_zeros()
    } else {
        v.leading_zeros()
    }
}

/// [`isqrt_timed`]'s result, with the GTE write and the loop passes the game's code makes on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Isqrt {
    pub value: i32,
    /// The GTE write the code makes (`LZCS = x`, then reads LZCR) when `x > 0`: (x, the LZCR it reads).
    pub gte: Option<(u32, u32)>,
    /// The loop passes: the bit-pair loop's (`n`) and the fraction loop's (`frac / 2` after a peeled odd step).
    pub loop_polls: u32,
}

/// `80081198` `isqrt(x, frac)`: `floor(sqrt(x * 4^frac))` for `x >= 0` (a bit-pair loop over the `n` pairs from
/// the GTE's leading-zero count, then `frac` more pairs of zeros). `x = 0` gives 0; `x < 0` runs 16 pairs over the
/// raw bits (garbage, never called so). All steps wrap in 32 bits; `frac` > 16 overflows the root. `None` for
/// `frac` outside 0..=64 (the game's loop would run ~2^31 times for a negative one; the game passes 0 and 6).
pub fn isqrt_timed(x: i32, frac: i32) -> Option<Isqrt> {
    if !(0..=64).contains(&frac) {
        return None;
    }
    if x == 0 {
        return Some(Isqrt {
            value: 0,
            gte: None,
            loop_polls: 0,
        });
    }
    let (mut n, gte) = if x >= 0 {
        let lz = lzcr(x as u32);
        ((33 - lz as i32) >> 1, Some((x as u32, lz)))
    } else {
        (16, None)
    };
    let mut loop_polls = n as u32;
    let (mut root, mut d, mut rem) = (0i32, 0i32, 0i32);
    let mut xs = x.wrapping_shl((32 - n - n) as u32);
    let step = |rem: &mut i32, d: &mut i32, root: &mut i32, bits: i32| {
        let r = (*rem << 2 | bits).wrapping_sub((*d << 1).wrapping_add(1));
        *d <<= 1;
        let take = r >= 0;
        if take {
            *rem = r;
            *d = d.wrapping_add(2);
        } else {
            *rem = rem.wrapping_shl(2) | bits;
        }
        *root = root.wrapping_shl(1) | take as i32;
    };
    while n != 0 {
        n -= 1;
        step(&mut rem, &mut d, &mut root, (xs as u32 >> 30) as i32);
        xs = xs.wrapping_shl(2);
    }
    for _ in 0..frac {
        step(&mut rem, &mut d, &mut root, 0);
    }
    loop_polls += (frac / 2) as u32;
    Some(Isqrt {
        value: root,
        gte,
        loop_polls,
    })
}

/// [`isqrt_timed`]'s value.
#[inline]
pub fn isqrt(x: i32, frac: i32) -> Option<i32> {
    isqrt_timed(x, frac).map(|r| r.value)
}

/// `80081198(x, 6)` as the opponents' driver calls it: `floor(sqrt(x * 4096))`, and 0 for `x <= 0` (that code
/// never passes a negative).
#[inline]
pub fn isqrt6_or_zero(x: i32) -> i32 {
    if x <= 0 { 0 } else { isqrt(x, 6).unwrap_or(0) }
}

// ---------------------------------------------------------------------------------------------------------
// Angles and lengths (ovl0)

/// `80044FC0` `angle_wrap(a)`: `a` wrapped to -2048..=2047 (4096 to a turn). The C is two loops (add or subtract
/// 4096 until inside); this is their closed form: `a < -2048`: `a + 4096 + ((t' + 4095) & -4096)`
/// with `t = -6144 - a`, `t' = (t as u32 > -6144 as u32) ? 0 : t`; else `a - ((a - min(a, 2047) + 4095) & -4096)`,
/// all wrapping. Equal to the loops for every input (where the closed form's multiple of 4096 wraps, it is off by
/// 2^32, which the final subtraction wraps away).
#[inline]
pub fn angle_wrap(a: i32) -> i32 {
    if a < -2048 {
        let t = (-6144i32).wrapping_sub(a);
        let t = if (t as u32) > (-6144i32 as u32) { 0 } else { t };
        a.wrapping_add(t.wrapping_add(4095) & -4096).wrapping_add(4096)
    } else {
        a.wrapping_sub(a.wrapping_sub(a.min(2047)).wrapping_add(4095) & -4096)
    }
}

/// `80045000` `angle_diff(a, b)`: `d = angle_wrap(a) - angle_wrap(b)`, then wrapped once more to -2048..=2047
/// (`d >= 2048`: `d - 4096`; `d < -2048`: `d + 4096`). It calls `80044FC0` twice (a, then b).
#[inline]
pub fn angle_diff(a: i32, b: i32) -> i32 {
    let d = angle_wrap(a).wrapping_sub(angle_wrap(b));
    if d > 2047 {
        d.wrapping_sub(4096)
    } else if d < -2048 {
        d.wrapping_add(4096)
    } else {
        d
    }
}

/// `8003C30C` `len2_approx(a, b)`: `|a| + |b| - min(|a|, |b|) / 2` (floor halving; `|i32::MIN|` stays
/// `i32::MIN`; wrapping) = `max + min / 2`: an approximation of `sqrt(a^2 + b^2)` that is never low and at most
/// 11.8% high (at `min = max / 2`).
#[inline]
pub fn len2_approx(a: i32, b: i32) -> i32 {
    let (a, b) = (a.wrapping_abs(), b.wrapping_abs());
    b.wrapping_add(a).wrapping_sub(a.min(b) >> 1)
}

/// `8003C344` `len3_approx(a, b, c)`: `max + (sum of the other two) / 4` over `|a|, |b|, |c|` (floor shift,
/// wrapping): a cheap 3D length, from 13.4% low (`|a| = |b| = |c|`) to about 6% high.
#[inline]
pub fn len3_approx(a: i32, b: i32, c: i32) -> i32 {
    let (a, b, c) = (a.wrapping_abs(), b.wrapping_abs(), c.wrapping_abs());
    let m = a.max(b);
    m.max(c).wrapping_add(m.min(c).wrapping_add(a.min(b)) >> 2)
}

#[cfg(test)]
mod tests;
