//! [`PartScales`]: what a car's graded parts change beyond GT2's own rows. Not GT2's.
//! Neutral scales leave every value of the engine block and the spec expansion as it was, so GT2's cars, replays and
//! recordings do not change. Both physics models read them: they act in the engine block ([`super::engine`]), which
//! also gives the shown power and the events' power limit, and in the spec expansion
//! (physics' `classic::physics::spec_expand`), at the spec's fine units and not GT2's shop bytes.

use super::engine::{EngineBlock, TurboStageBlock, curve_lookup, engine_block, turbo_shape};
use super::race_spec::RaceSpec;

/// 1.0 in the scales.
pub const ONE: i32 = 4096;

/// A car's part modifiers, added up over its fitted parts. Scales are Q12 (4096 = 1.0 = no change).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PartScales {
    /// Torque below the torque peak: in full up to 70% of the peak's speed, fading to nothing at the peak.
    pub torque_low: i32,
    /// Torque above the torque peak: from nothing at the peak to full at the power peak and past it.
    pub torque_high: i32,
    /// Torque at every engine speed.
    pub torque_all: i32,
    /// Moves the torque peak and all above it by this many rpm, at the same peak power: up trades low-end torque for
    /// revs, down the other way. The automatic box's shift speed (the redline) goes with it.
    pub band_rpm: i32,
    /// Added to the rev limit, rpm. The automatic box keeps its shift speed: past the power peak a later shift is slower
    /// (measured), so the revs are the driver's to use.
    pub rev_limit_rpm: i32,
    /// Added to the speed the automatic box shifts at, rpm (never more than 0): a limit taken down takes it along.
    pub shift_rpm: i32,
    /// The engine's own inertia (less: the revs rise and fall faster).
    pub engine_inertia: i32,
    /// The turbo's boost. The engine without boost stays as it was; the torque under boost follows.
    pub boost: i32,
    /// Added to the engine speed each turbo stage is full at, rpm (negative: boost comes sooner).
    pub spool_rpm: i32,
    /// How fast the boost follows the throttle.
    pub boost_rate: i32,
    /// How long a shift takes to close (less: quicker, and harder on the wheels). On GT2's cars the clutch passes
    /// nothing while a shift closes and the engine's drag alone slows it; here it passes as much as the time asks for.
    pub shift_time: i32,
    /// The LSD's lock under power.
    pub lsd_lock: i32,
    /// The stabilizers' rate, front and rear.
    pub roll_stiffness: i32,
    /// The wheels', hubs' and brakes' weight (the car's whole weight stays).
    pub unsprung: i32,
    /// The center of gravity lowered by this many micrometers.
    pub cg_drop_um: i32,
    /// Torque at low, middle and high revs of the car's own rev limit ([`rev_windows`]).
    pub torque_rev: [i32; 3],
    /// The stabilizers' rate at the front and at the rear, on top of [`PartScales::roll_stiffness`].
    pub roll_axle: [i32; 2],
    /// The electronics: the stability control's gain and threshold, the traction control's relief in corners and gain, and
    /// what a yaw control moves between its wheels. GT2 keeps them in small whole numbers, so a part's share goes on after.
    pub electronics: [i32; 5],
}

/// The derived text, with [`PartScales::shift_rpm`], [`PartScales::torque_rev`], [`PartScales::roll_axle`] and [`PartScales::electronics`] only when they are not neutral: the text of a car from before it stays.
impl std::fmt::Debug for PartScales {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("PartScales");
        d.field("torque_low", &self.torque_low)
            .field("torque_high", &self.torque_high)
            .field("torque_all", &self.torque_all)
            .field("band_rpm", &self.band_rpm)
            .field("rev_limit_rpm", &self.rev_limit_rpm)
            .field("engine_inertia", &self.engine_inertia)
            .field("boost", &self.boost)
            .field("spool_rpm", &self.spool_rpm)
            .field("boost_rate", &self.boost_rate)
            .field("shift_time", &self.shift_time)
            .field("lsd_lock", &self.lsd_lock)
            .field("roll_stiffness", &self.roll_stiffness)
            .field("unsprung", &self.unsprung)
            .field("cg_drop_um", &self.cg_drop_um);
        if self.shift_rpm != 0 {
            d.field("shift_rpm", &self.shift_rpm);
        }
        if self.torque_rev != [ONE; 3] {
            d.field("torque_rev", &self.torque_rev);
        }
        if self.roll_axle != [ONE; 2] {
            d.field("roll_axle", &self.roll_axle);
        }
        if self.electronics != [ONE; 5] {
            d.field("electronics", &self.electronics);
        }
        d.finish()
    }
}

/// How much an engine speed of `share` of the rev limit is low, middle and high revs: low below 40%, middle from 50 to
/// 70%, high from 80%, and straight from one to the next between. The three always add up to 1.
pub fn rev_windows(share: f64) -> [f64; 3] {
    let (low, high) = (1.0 - ramp(share, 0.4, 0.5), ramp(share, 0.7, 0.8));
    [low, 1.0 - low - high, high]
}

impl PartScales {
    pub const NEUTRAL: PartScales = PartScales {
        torque_low: ONE,
        torque_high: ONE,
        torque_all: ONE,
        band_rpm: 0,
        rev_limit_rpm: 0,
        shift_rpm: 0,
        engine_inertia: ONE,
        boost: ONE,
        spool_rpm: 0,
        boost_rate: ONE,
        shift_time: ONE,
        lsd_lock: ONE,
        roll_stiffness: ONE,
        unsprung: ONE,
        cg_drop_um: 0,
        torque_rev: [ONE; 3],
        roll_axle: [ONE; 2],
        electronics: [ONE; 5],
    };

    pub fn is_neutral(&self) -> bool {
        *self == PartScales::NEUTRAL
    }
}

impl Default for PartScales {
    fn default() -> Self {
        PartScales::NEUTRAL
    }
}

/// `v` scaled by the Q12 `s`, toward negative infinity; `v` itself at 1.0.
pub fn scaled(v: i32, s: i32) -> i32 {
    if s == ONE {
        return v;
    }
    (i64::from(v) * i64::from(s.max(0)) >> 12).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

impl RaceSpec {
    /// Fits the modifiers of a car's parts: the scales as they are, and `weight_kg` added to the car's weight (the
    /// weight every reader of the spec sees).
    pub fn fit_parts(&mut self, scales: PartScales, weight_kg: i32) {
        self.part_scales = scales;
        if weight_kg != 0 {
            self.body.weight.0 = self.body.weight.0.saturating_add(weight_kg).max(1);
        }
    }
}

/// The peak of torque times engine speed under the rev limit, to compare two specs by: the shown power's own steps
/// are over 1% apart on a small engine. None: the spec has no torque curve.
pub fn peak_power(spec: &RaceSpec) -> Option<f64> {
    let b = engine_block(spec);
    if b.omega.is_empty() || b.omega.len() != b.torque.len() {
        return None;
    }
    let at = |r: i32| f64::from(curve_lookup(&b.omega, &b.torque, omega_of(f64::from(r)))) * f64::from(r);
    (1..=b.rev_limit / 100).map(|n| at(n * 100)).reduce(f64::max).filter(|p| *p > 0.0)
}

/// rpm of an engine speed in rev/s Q12.
fn rpm_of(omega: i32) -> f64 {
    f64::from(omega) * 60.0 / 4096.0
}

fn omega_of(rpm: f64) -> i32 {
    (rpm * 4096.0 / 60.0).round() as i32
}

/// 0 at `a`, 1 at `b`, straight between and flat outside.
fn ramp(x: f64, a: f64, b: f64) -> f64 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}

/// Applies the engine's scales to a finished engine block. Plain `f64` arithmetic, rounded back to the block's
/// integers: the same on every machine.
pub(super) fn apply_to_engine(b: &mut EngineBlock, s: &PartScales) {
    if s.is_neutral() || b.omega.is_empty() || b.omega.len() != b.torque.len() {
        return;
    }
    let q = |v: i32| f64::from(v) / f64::from(ONE);
    turbo(b, s);
    let mut x: Vec<f64> = b.omega.iter().map(|&w| rpm_of(w)).collect();
    let mut y: Vec<f64> = b.torque.iter().map(|&t| f64::from(t)).collect();
    let limit = f64::from(b.rev_limit);
    let new_limit = (limit + f64::from(s.rev_limit_rpm)).clamp(1000.0, 32_000.0);
    let peak_of = |f: &dyn Fn(usize) -> f64| (0..x.len()).fold(0, |m, i| if f(i) > f(m) { i } else { m });
    let (it, ip) = (peak_of(&|i| y[i]), peak_of(&|i| y[i] * x[i]));
    let (mut tq_rpm, mut ps_rpm) = (x[it], x[ip]);
    // the band: the torque peak and all above it move; below it the move fades to nothing at the first point
    if s.band_rpm != 0 && tq_rpm > x[0] {
        let room = (tq_rpm - x[0]) / 2.0;
        // the power peak stays at least 200 rpm inside the rev limit
        let up = (new_limit - 200.0 - ps_rpm).clamp(0.0, room);
        let d = f64::from(s.band_rpm).clamp(-room, up);
        let gain = ps_rpm / (ps_rpm + d);
        let x0 = x[0];
        for (xi, yi) in x.iter_mut().zip(&mut y) {
            let k = ramp(*xi, x0, tq_rpm);
            *xi += d * k;
            *yi *= 1.0 + (gain - 1.0) * k;
        }
        tq_rpm += d;
        ps_rpm += d;
    }
    // at least 500 rpm of rise, for engines whose power peaks with their torque
    let full = ps_rpm.max(tq_rpm + 500.0);
    for (&xi, yi) in x.iter().zip(&mut y) {
        let low = if tq_rpm > 0.0 { 1.0 - ramp(xi, 0.7 * tq_rpm, tq_rpm) } else { 0.0 };
        let high = ramp(xi, tq_rpm, full);
        *yi *= q(s.torque_all) * (1.0 + (q(s.torque_low) - 1.0) * low) * (1.0 + (q(s.torque_high) - 1.0) * high);
        if s.torque_rev != [ONE; 3] {
            let w = rev_windows(xi / limit.max(1.0));
            *yi *= w.iter().zip(s.torque_rev).map(|(w, t)| w * q(t)).sum::<f64>();
        }
    }
    // a raised rev limit past the curve's end: the torque falls on as it did, and the power never grows there
    let n = x.len();
    if new_limit > limit && x[n - 1] < new_limit {
        let (from, t) = (x[n - 1].max(limit), y[n - 1]);
        let slope = if n >= 2 && x[n - 1] > x[n - 2] { (t - y[n - 2]) / (x[n - 1] - x[n - 2]) } else { 0.0 };
        let end = (t * from / new_limit).min(t + slope * (new_limit - from)).max(0.0);
        if from > x[n - 1] + 1.0 {
            x.push(from);
            y.push(t);
        }
        x.push(new_limit);
        y.push(end);
    }
    b.omega = x.iter().map(|&v| omega_of(v)).collect();
    b.torque = y.iter().map(|&v| v.round() as i32).collect();
    b.rev_limit = new_limit.round() as i32;
}

/// The turbo's scales: the stages themselves, and the curve. The curve is the torque under full boost, so it takes
/// the new boost over the old at each engine speed.
fn turbo(b: &mut EngineBlock, s: &PartScales) {
    if b.boost_max == 0 || (s.boost == ONE && s.spool_rpm == 0 && s.boost_rate == ONE) {
        return;
    }
    let old = (b.turbo, b.boost_max);
    let s16 = |v: i32| v.clamp(0, i32::from(i16::MAX));
    b.boost_max = s16(scaled(b.boost_max, s.boost)).max(1);
    for st in b.turbo.iter_mut().filter(|st| st.boost != 0) {
        let rpm = s16((st.rpm + s.spool_rpm).max(500));
        let boost = s16(scaled(st.boost, s.boost));
        *st = TurboStageBlock {
            rpm,
            boost,
            b: scaled(st.b, s.boost_rate),
            curvature: classic_core::math::div_shift(boost, (rpm * rpm) >> 12, 0),
            kind: st.kind,
        };
    }
    let cap = |(t, max): &([TurboStageBlock; 2], i32), p: i32| f64::from(turbo_shape(t, p, p).min(max + 4096));
    let new = (b.turbo, b.boost_max);
    for (t, &w) in b.torque.iter_mut().zip(&b.omega) {
        let p = rpm_of(w).round() as i32;
        let was = cap(&old, p);
        if was > 0.0 {
            *t = (f64::from(*t) * cap(&new, p) / was).round() as i32;
        }
    }
}

#[cfg(test)]
mod tests;
