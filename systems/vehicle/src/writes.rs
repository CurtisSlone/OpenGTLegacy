//! The row writes the title presenters share. Each takes values already in GT2's integer form, or the spec
//! value and the rule that makes it one; what differs between titles is an argument.

use ovol::models::records::gt2_rows as r;
use ovol::models::records::spec::{Axle, CarSpec, Damper, Diff, Turbo};

use crate::fields::{self, DamperRow, EngineCurve, StepRange};
use crate::gt2::{self, DAMPER_N, MM, PCT, RPM_100, need, u8_, u16_};

/// How a value is put in a row's (min, max, default) fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The whole range at the value: min = max = default.
    Pin,
    /// The value as the default, the range widened to hold it.
    Widen,
}

fn hold(min: &mut u8, max: &mut u8, default: &mut u8, v: u8, how: Hold) {
    (*min, *max, *default) = match how {
        Hold::Pin => (v, v, v),
        Hold::Widen => ((*min).min(v), (*max).max(v), v),
    };
}

/// One axle's camber (0.1 degree; axle 0 front, else rear).
pub fn camber(su: &mut r::DbSuspension, axle: usize, v: u8, how: Hold) {
    if axle == 0 {
        hold(&mut su.camber_min_f, &mut su.camber_max_f, &mut su.camber_f, v, how);
    } else {
        hold(&mut su.camber_min_r, &mut su.camber_max_r, &mut su.camber_r, v, how);
    }
}

/// One axle's ride height (mm).
pub fn ride(su: &mut r::DbSuspension, axle: usize, v: u8, how: Hold) {
    if axle == 0 {
        hold(&mut su.ride_min_f, &mut su.ride_max_f, &mut su.ride_f, v, how);
    } else {
        hold(&mut su.ride_min_r, &mut su.ride_max_r, &mut su.ride_r, v, how);
    }
}

/// One axle's spring (GT2's map position).
pub fn spring(su: &mut r::DbSuspension, axle: usize, v: u8, how: Hold) {
    if axle == 0 {
        hold(&mut su.spring_min_f, &mut su.spring_max_f, &mut su.spring_f, v, how);
    } else {
        hold(&mut su.spring_min_r, &mut su.spring_max_r, &mut su.spring_r, v, how);
    }
}

/// One axle's downforce (Cl x 100).
pub fn downforce(rm: &mut r::DbRacingModify, axle: usize, v: u8, how: Hold) {
    if axle == 0 {
        hold(&mut rm.cl_f_min, &mut rm.cl_f_max, &mut rm.cl_f, v, how);
    } else {
        hold(&mut rm.cl_r_min, &mut rm.cl_r_max, &mut rm.cl_r, v, how);
    }
}

/// The chassis row's front weight, length, height, wheelbase, mass (`mass`, kg) and GT2's inertia steps from
/// the mass. `grip`: the rule that makes the spec's chassis grip GT2's byte (None: the row's grip stays).
pub fn chassis(c: &mut r::DbChassis, s: &CarSpec, mass: f64, grip: Option<fn(f64) -> u8>) -> Result<(), String> {
    c.front_weight = u8_(need(s.body.front_weight, "body.front_weight")?, PCT);
    if let Some(grip) = grip {
        c.grip_f = grip(need(s.body.chassis_grip[0], "body.chassis_grip.0")?);
        c.grip_r = grip(need(s.body.chassis_grip[1], "body.chassis_grip.1")?);
    }
    c.length = u16_(need(s.body.length_m, "body.length_m")?, MM);
    c.height = u16_(need(s.body.height_m, "body.height_m")?, MM);
    c.wheelbase = u16_(need(s.body.wheelbase_m, "body.wheelbase_m")?, MM);
    c.mass = mass.round().clamp(0.0, 65535.0) as u16;
    (c.yaw_inertia, c.pitch_inertia, c.roll_inertia) = gt2::inertia_rule(mass);
    Ok(())
}

/// The racing modification row's tracks (front, rear) and body width, from meters.
pub fn track_width(rm: &mut r::DbRacingModify, track_m: [f64; 2], width_m: f64) {
    rm.track_f = u16_(track_m[0], MM);
    rm.track_r = u16_(track_m[1], MM);
    rm.width = u16_(width_m, MM);
}

/// The engine row's curve: `points` (x 100 rpm, 0.01 kgf.m; the first 16) and their count. The slots past the
/// points take `past`, or stay as they are when it is None.
pub fn curve(e: &mut r::DbEngine, points: &[(u8, u16)], past: Option<(u8, u16)>) {
    let mut c = EngineCurve::of(e);
    if let Some((rpm, torque)) = past {
        (c.rpm, c.torque) = ([rpm; 16], [torque; 16]);
    }
    for (k, p) in points.iter().take(16).enumerate() {
        (c.rpm[k], c.torque[k]) = *p;
    }
    c.put(e);
    e.n_points = points.len().min(16) as u8;
}

/// The gear row's ratio slots (x 1000): `reverse`, then the first 7 of `forward`; 0xFFFF in the slots past
/// them. The gear count is not changed.
pub fn ratios(g: &mut r::DbGear, reverse: u16, forward: &[u16]) {
    let mut slots = [0xFFFFu16; 8];
    slots[0] = reverse;
    for (k, x) in forward.iter().take(7).enumerate() {
        slots[k + 1] = *x;
    }
    fields::set_gear_ratios(g, slots);
}

/// The gear row's final drive (x 1000), the whole range at it.
pub fn final_drive(g: &mut r::DbGear, v: u16) {
    (g.final_default, g.final_min, g.final_max) = (v, v, v);
}

/// The drivetrain row's center split: the spec's on a 4WD layout (2) when it has one, else the row's; 255 on
/// any other layout.
pub fn center_split(dt: &mut r::DbDrivetrain, layout: u8, split: Option<f64>) {
    dt.center_split = if layout == 2 {
        split.map_or(dt.center_split, |x| u8_(x, PCT))
    } else {
        255
    };
}

/// The LSD row's kind and steps per axle, for each axle the spec has a differential on.
pub fn lsd(l: &mut r::DbLsd, diffs: &[Option<Diff>; 2]) {
    if let Some(d) = &diffs[0] {
        (l.kind_f, l.initial_f, l.accel_f, l.decel_f) = (d.kind_raw, d.initial_step, d.accel_step, d.decel_step);
    }
    if let Some(d) = &diffs[1] {
        (l.kind_r, l.initial_r, l.accel_r, l.decel_r) = (d.kind_raw, d.initial_step, d.accel_step, d.decel_step);
    }
}

/// The brake row from GT2's front step: [`gt2::gt2_brakes`].
pub fn brakes(br: &mut r::DbBrake, front: u8) {
    (br.torque_f, br.torque_r, br.handbrake) = gt2::gt2_brakes(front);
}

/// The four dampers (bound front, rebound front, bound rear, rebound rear) as one-step rows that hold the
/// stock forces: the builder reads a one-step row's low end.
pub fn stock_dampers(su: &mut r::DbSuspension, d: [Damper; 4]) {
    fields::set_dampers(
        su,
        d.map(|x| {
            let (lo, hi) = (u8_(x.low_force_n, DAMPER_N), u8_(x.high_force_n, DAMPER_N));
            DamperRow {
                steps: 1,
                low: StepRange { min: lo, max: lo, default: 1 },
                high: StepRange { min: hi, max: hi, default: 1 },
            }
        }),
    );
}

/// [`stock_dampers`] from the spec's axles when all four dampers are there; else the rows stay and a note
/// says so.
pub fn axle_dampers(su: &mut r::DbSuspension, ax: &[Axle; 2], notes: &mut Vec<String>) {
    match (ax[0].bound, ax[0].rebound, ax[1].bound, ax[1].rebound) {
        (Some(a), Some(b), Some(c), Some(d)) => stock_dampers(su, [a, b, c, d]),
        _ => notes.push("no dampers in the record: the donor's rows".into()),
    }
}

/// How a title's turbo bytes reach GT2's turbo kit row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurboRule {
    /// GT2's builder turns the turbo off unless the gauge and stage 1's three bytes are all set: then every
    /// byte is 0. `stage2_whole`: stage 2 too is 0 unless its three bytes are all set (else stage 2's bytes
    /// are written as stored).
    Gated { stage2_whole: bool },
    /// The bytes as stored.
    AsStored,
}

/// The turbo kit row's gauge and two stages from the spec's turbo (the gauge and the six stage bytes: boost
/// x 10, rpm / 100, lag rate x 10). The row's other bytes stay.
pub fn turbo(t: &mut r::DbTurboKit, turbo: &Turbo, rule: TurboRule) {
    let stage = |k: usize| {
        turbo.stages.get(k).map_or([0; 3], |s| {
            [u8_(s.boost, 0.1), u8_(s.rpm, RPM_100), u8_(s.lag_rate_ps, 0.1)]
        })
    };
    let mut gauge = turbo.gauge_max.map_or(0, |g| u8_(g, 0.1));
    let (mut s1, mut s2) = (stage(0), stage(1));
    if let TurboRule::Gated { stage2_whole } = rule {
        if gauge == 0 || s1.contains(&0) {
            (gauge, s1, s2) = (0, [0; 3], [0; 3]);
        } else if stage2_whole && s2.contains(&0) {
            s2 = [0; 3];
        }
    }
    t.gauge_max = gauge;
    [t.s1_boost, t.s1_rpm, t.s1_lag] = s1;
    [t.s2_boost, t.s2_rpm, t.s2_lag] = s2;
}

#[cfg(test)]
mod tests;
