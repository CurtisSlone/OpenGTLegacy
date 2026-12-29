//! The engine block (resident `80075238` with the turbo `80074FD8` / `80074F84` / `80074E34`) and the shown power
//! and torque (`80075840` = `80075238` + `800755CC`, lookup `80075C3C`).
//! The race's spec expansion (`gt2_world::physics::spec_expand`) takes its engine from
//! [`engine_block`]; the garage, the parts screens and the events' power limit take [`ShownPower`].

// Per-point loops index several parallel tables at once, as GT2's code does.
#![allow(clippy::needless_range_loop)]

use engine_core::units::W_PER_DISC_PS;
use classic_core::math::{div_shift, div32, div64, q12_mul as q12};

use super::race_spec::RaceSpec;

#[inline]
fn s16(v: i32) -> i32 {
    v as i16 as i32
}

/// `(v x 40141 x 4) >> 12` with GT2's rounding toward zero for negative (kgf.m -> 1/4 N.m, 39.2).
#[inline]
fn kgf_to_q4(v: i32) -> i32 {
    let t = v.wrapping_mul(160_564);
    (if t < 0 { t + 4095 } else { t }) >> 12
}

/// One turbo stage of the engine block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurboStageBlock {
    /// rpm (s16).
    pub rpm: i32,
    /// Boost, bar Q12 (s16).
    pub boost: i32,
    /// bar Q12.
    pub b: i32,
    pub curvature: i32,
    /// 0 (kinds 1 and 2 are dead code).
    pub kind: u8,
}

/// The car's engine block (GT2 car+0xA8..+0x157, pointers aside), in the game's integers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineBlock {
    /// Engine speed of each curve point, rev/s Q12.
    pub omega: Vec<i32>,
    /// Torque at each point, 1/4 N.m, with the power multipliers and the turbo shaping applied.
    pub torque: Vec<i32>,
    /// rpm (u16): max(rev limit, redline + 500).
    pub rev_limit: i32,
    /// rpm.
    pub idle: i32,
    /// Engine drag torque over the top point's speed.
    pub friction: i32,
    /// bar Q12 (s16); 0 = no turbo.
    pub boost_max: i32,
    pub turbo: [TurboStageBlock; 2],
}

/// Resident `80074E34`: 4096 + the two boost stages' parabolas at rpm a (stage 1) and b (stage 2).
pub fn turbo_shape(t: &[TurboStageBlock; 2], a: i32, b: i32) -> i32 {
    let mut tot = 0i32;
    for (st, p) in t.iter().zip([a, b]) {
        let g = st.boost;
        if g == 0 {
            continue;
        }
        let (k, cc) = (st.rpm, st.curvature);
        let v = if p < k {
            match st.kind {
                0 => g - ((cc * (((p - k) * (p - k)) >> 12)) >> 12),
                1 => (cc * ((p * p) >> 12)) >> 12,
                2 => div32(g * p, k),
                _ => 0,
            }
        } else if p < 3 * k {
            let d = ((p - k) * (p - k)) >> 12;
            let q = if cc >= 0 { cc / 4 } else { (cc + 3) >> 2 };
            g - ((q * d) >> 12)
        } else {
            0
        };
        tot = tot.wrapping_add(v);
    }
    tot + 4096
}

/// Which branches [`engine_block`] took (for the world's branch marks).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineBranches {
    pub rev_limit_from_curve: bool,
    pub rev_limit_floor: bool,
    pub last_torque_copied: bool,
    pub turbo: bool,
    pub turbo_second_stage: bool,
    /// The point count was outside 1..=16 and was clamped (never on GT2's own data).
    pub curve_points_clamped: bool,
}

/// Resident `80075238(spec, car+0xA8)` in full (a last torque point of 0 takes the one before, as the game does on
/// its spec).
pub fn engine_block(spec: &RaceSpec) -> EngineBlock {
    engine_block_marked(spec).0
}

/// [`engine_block`] and the branches it took.
pub fn engine_block_marked(spec: &RaceSpec) -> (EngineBlock, EngineBranches) {
    let e = &spec.engine;
    let mut br = EngineBranches::default();
    // GT2's spec holds 16 points and its data uses 1..=16. A count past 16 (an import's 17..24-point curve; the GT2
    // export resamples those) or 0 would index outside the slots: taken as 16 / 1 here, never a
    // panic. GT2's own cars never reach the clamp.
    let n = (e.curve_points as usize).clamp(1, e.rpm_points.len());
    br.curve_points_clamped = n != e.curve_points as usize;
    let mut tp = e.torque_points;
    let mut out = EngineBlock {
        idle: e.idle.0 * 10,
        ..Default::default()
    };
    let lim = if e.rev_limit.0 != 0 {
        e.rev_limit.0
    } else {
        br.rev_limit_from_curve = true;
        e.rpm_points[n - 1].0
    } * 100;
    let lo = e.redline.0 * 100 + 500;
    out.rev_limit = if (lim & 0xFFFF) >= lo {
        lim & 0xFFFF
    } else {
        br.rev_limit_floor = true;
        lo
    } & 0xFFFF;
    if n >= 2 && tp[n - 1] == 0 {
        br.last_torque_copied = true;
        tp[n - 1] = tp[n - 2];
    }
    let s1 = (if e.turbo_low_rpm_power.0 != 0 {
        e.turbo_low_rpm_power.0
    } else {
        100
    }) * 10;
    let v3 = if e.upgrade_permille != 0 {
        e.upgrade_permille as i32
    } else {
        1000
    };
    let s6 = e.rpm_points[0].0;
    let fp = e.rpm_points[n - 1].0;
    let mut a2 = if e.power_x10 != 0 { e.power_x10 as i32 } else { 1000 };
    if a2 < 256 {
        a2 *= 10;
    }
    let mut omega = Vec::with_capacity(n);
    let mut torque = Vec::with_capacity(n);
    for i in 0..n {
        let r = e.rpm_points[i].0;
        omega.push(((r * 25) << 14) / 60);
        let t = kgf_to_q4(tp[i] as i32);
        let mul = a2.wrapping_mul(s1 + div32((v3 - s1) * (r - s6), fp - s6));
        torque.push(div64(t as i64 * mul as i64, 100_000_000) as i32);
    }
    out.friction = div_shift(kgf_to_q4(e.drag_kgfm as i32), omega[n - 1], 0);
    // turbo (80074FD8)
    let tu = &e.turbo;
    let mut gauge = 0;
    if tu.gauge_max_x10 != 0 && tu.stages[0].rpm.0 != 0 && tu.stages[0].boost_x10 != 0 && tu.stages[0].b_x10 != 0 {
        gauge = s16(((tu.gauge_max_x10 as i32) << 12) / 10);
    }
    out.boost_max = gauge;
    if gauge != 0 {
        br.turbo = true;
        for (i, st) in tu.stages.iter().enumerate() {
            if i == 1 && !(st.rpm.0 != 0 && st.boost_x10 != 0 && st.b_x10 != 0) {
                break;
            }
            if i == 1 {
                br.turbo_second_stage = true;
            }
            let k = s16(st.rpm.0 * 100);
            let boost = s16(((st.boost_x10 as i32) << 12) / 10);
            out.turbo[i] = TurboStageBlock {
                rpm: k,
                boost,
                b: ((st.b_x10 as i32) << 12) / 10,
                curvature: div_shift(boost, (k * k) >> 12, 0),
                kind: if st.kind < 3 { st.kind } else { 0 },
            };
        }
        for i in 0..n {
            let p = s16(e.rpm_points[i].0 * 100);
            let sh = turbo_shape(&out.turbo, p, p);
            let cap = sh.min(gauge + 4096);
            torque[i] = q12(div_shift(cap, sh, 0), torque[i]);
        }
    }
    out.omega = omega;
    out.torque = torque;
    // the graded parts' modifiers (not GT2's): neutral scales change nothing
    super::part_scales::apply_to_engine(&mut out, &spec.part_scales);
    (out, br)
}

/// Resident `80075C3C`: piecewise-linear lookup over ascending x (binary search while 4+ apart, then a scan),
/// clamped at the ends; the step is `(s64)(y1 - y0) * (v - x0) / (x1 - x0)` truncating, + y0.
pub fn curve_lookup(x: &[i32], y: &[i32], v: i32) -> i32 {
    let last = x.len() - 1;
    if x[0] >= v {
        return y[0];
    }
    if v >= x[last] {
        return y[last];
    }
    let (mut lo, mut hi) = (0usize, last);
    while hi - lo >= 4 {
        let mid = (hi + lo) / 2;
        if v < x[mid] {
            hi = mid;
        } else if v == x[mid] {
            return y[mid];
        } else {
            lo = mid;
        }
    }
    let mut i = lo;
    while i < hi {
        if v < x[i] {
            break;
        }
        i += 1;
    }
    let (x0, y0) = (x[i - 1], y[i - 1]);
    let d = y[i].wrapping_sub(y0) as i64 * v.wrapping_sub(x0) as i64;
    (div64(d, x[i].wrapping_sub(x0) as i64) as i32).wrapping_add(y0)
}

/// What the garage and the parts screens show: the peaks of the power and torque curves (every 100 rpm up to the
/// rev limit) and the curve at its own rpm points (`800755CC`'s output).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShownPower {
    /// The peak power in GT2's stored unit, PS (s16).
    pub power_ps: i16,
    pub power_rpm: u16,
    /// kgf.m x 10 (divisor 39, 0.5 % high).
    pub torque_x10: i16,
    pub torque_rpm: u16,
    /// rpm.
    pub rev_limit: i32,
    /// The curve's rpm points rounded to 100 rpm (only rising ones).
    pub rpm: Vec<i32>,
    /// GT2's stored units, PS and kgf.m x 10, at each of `rpm` (None past the top of the walk).
    pub ps_at: Vec<Option<i16>>,
    pub torque_at: Vec<Option<i16>>,
}

impl ShownPower {
    /// The power in kW, from the stored unit.
    pub fn power_kw(&self) -> f64 {
        self.power_ps as f64 * (W_PER_DISC_PS / 1000.0)
    }
    /// The torque in N.m (kgf.m x 9.80665).
    pub fn torque_nm(&self) -> f64 {
        self.torque_x10 as f64 / 10.0 * 9.806_65
    }
}

/// Resident `80075840(spec, out)`: the engine block, then `800755CC`.
pub fn shown_power(spec: &RaceSpec) -> ShownPower {
    shown_power_of(&engine_block(spec))
}

/// `800755CC` on an engine block.
pub fn shown_power_of(eb: &EngineBlock) -> ShownPower {
    let (om, tq) = (&eb.omega, &eb.torque);
    let mut rpms: Vec<i32> = Vec::new();
    for &w in om {
        let v = 60 * w;
        let v = (if v < 0 { v + 4095 } else { v }) >> 12;
        let r = (v + 50) / 100 * 100;
        if rpms.last().is_some_and(|&l| l >= r) {
            continue;
        }
        rpms.push(r);
    }
    let lim = eb.rev_limit;
    let top = lim.max(*rpms.last().unwrap());
    let (mut best_ps, mut best_tq, mut ps_rpm, mut tq_rpm) = (0i32, 0i32, 0i32, 0i32);
    let mut ps_at = vec![None; rpms.len()];
    let mut tq_at = vec![None; rpms.len()];
    let mut y = 0;
    let mut r = rpms[0];
    while r <= top {
        let t = curve_lookup(om, tq, (r << 12) / 60);
        let t10 = 10 * t / 39;
        let ps = div_shift(q12(div_shift(t, 40141, 0), r), 2864, 0);
        if y < rpms.len() && rpms[y] == r {
            ps_at[y] = Some(ps as i16);
            tq_at[y] = Some(t10 as i16);
            y += 1;
        }
        if lim >= r {
            if t10 > best_tq {
                best_tq = t10;
                tq_rpm = r;
            }
            if ps > best_ps {
                best_ps = ps;
                ps_rpm = r;
            }
        }
        r += 100;
    }
    ShownPower {
        power_ps: best_ps as i16,
        power_rpm: ps_rpm as u16,
        torque_x10: best_tq as i16,
        torque_rpm: tq_rpm as u16,
        rev_limit: lim,
        rpm: rpms,
        ps_at,
        torque_at: tq_at,
    }
}
