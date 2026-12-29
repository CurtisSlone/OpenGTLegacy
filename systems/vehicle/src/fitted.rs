//! The part options a player fits, on a presented car's GT2 rows.
//!
//! A car's stock options go through the spec ([`crate::spec::Tuned`]). Fitted options (the career's parts: the
//! generated options of GT1, GT3 and GT4 cars) are applied here, after the presenter has made the car's own GT2
//! rows, on the row value GT2's builder reads for each tunable path. Two reasons: the presenters' import rules do
//! not carry every spec value to the rows (the compound, the inertias, the downforce and the brakes come from
//! rules or the donor), and the generated operations were measured on GT2's race spec, so they are in GT2's units
//! and signs (camber: positive is more negative camber, as GT2's byte).
//!
//! The order is fixed:
//!
//! 1. the options sorted by their kind's place in [`FITTED_ORDER`] (GT2's car database block order, the order of
//!    `title_gt2::shop::KINDS`), a kind not in it after those, in the order given; one option a kind (GT2's
//!    set-up has one slot a kind), two is an error;
//! 2. each option's operations in their stored order;
//! 3. every path's value is read from the rows once, the operations run on it as real numbers, and it is written
//!    back once at the end (rounded to GT2's unit), in the order the paths were first changed. Rounding happens
//!    once a path however many options change it.
//!
//! With no option fitted nothing is read or written: the rows are the stock rows, byte for byte.

use ovol::models::records::tuning::{How, Op, PartOption, Tuning};
use ovol::models::records::value::Value;

use crate::fields::{self, EngineCurve};
use crate::gt2::{BRAKE_STEP, DEG_10, KGFM_100, MM, PCT, RATIO, RPM_100, TORQUE_MAX};
use crate::rows::CarRowSet;
use crate::writes::{self, Hold};
use crate::spec::{changed, number};

/// The kinds' order fitted options apply in: GT2's car database block order (`title_gt2::shop::KINDS`).
pub const FITTED_ORDER: &[&str] = &[
    "brakes",
    "brake_controller",
    "weight_reduction",
    "racing_modification",
    "port_polish",
    "engine_balance",
    "displacement",
    "computer",
    "na_tune",
    "turbo",
    "flywheel",
    "clutch",
    "driveshaft",
    "transmission",
    "suspension",
    "intercooler",
    "muffler",
    "lsd",
    "tires",
    "asc",
    "tcs",
];

/// GT2's row units of the spec values the layouts do not share with [`crate::gt2`]: yaw inertia (kg.m^2 a step),
/// roll inertia, engine drag (N.m) and clutch inertia (GT2's `DbChassis` and `DbDrivetrain` layouts).
const YAW: f64 = 100.0;
const ROLL: f64 = 15.915_494_309_189_533;
const DRAG: f64 = 9.8;
const CLUTCH_INERTIA: f64 = 0.01;

/// The paths carried to the rows (the others a fitted option names are noted and skipped).
pub const CARRIED: &[&str] = &[
    "body.mass_kg",
    "body.inertia.yaw_kgm2",
    "body.inertia.roll_kgm2",
    "body.ride_height_m.0",
    "body.ride_height_m.1",
    "aero.cd",
    "aero.cl.0",
    "aero.cl.1",
    "engine.torque_curve",
    "engine.redline_rpm",
    "engine.rev_limit_rpm",
    "engine.drag_nm",
    "gearbox.ratios",
    "gearbox.final_drive",
    "gearbox.clutch.inertia_kgm2",
    "brakes.torque_nm.0",
    "brakes.torque_nm.1",
    "axles.0.camber_rad",
    "axles.1.camber_rad",
    "tires.0.compound.grip",
    "tires.1.compound.grip",
];

/// What fitting did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    /// One line an operation applied (`kind stage: path how value`).
    pub tuned: Vec<String>,
    /// What could not be carried or was capped at a row field's range.
    pub notes: Vec<String>,
}

/// The options of shop items `items` (an item's ID is its place in the car's `tuning.parts`, as every install
/// writes them: GT2's 50 shop items in ID order).
pub fn options_of(t: &Tuning, items: &[u8]) -> Result<Vec<PartOption>, String> {
    items
        .iter()
        .map(|&i| {
            t.parts
                .get(usize::from(i))
                .cloned()
                .ok_or_else(|| format!("item {i}: the car has {} part options", t.parts.len()))
        })
        .collect()
}

/// The options of the parts `(kind, stage)` (how the career names a fitted part: `Part::kind`, `Part::stage`): the
/// car's own option of that kind and stage. A part the car has no option for is an error.
pub fn options_for<'a>(t: &Tuning, parts: impl IntoIterator<Item = (&'a str, u8)>) -> Result<Vec<PartOption>, String> {
    parts
        .into_iter()
        .map(|(kind, stage)| {
            t.parts
                .iter()
                .find(|o| o.kind == kind && o.stage == stage)
                .cloned()
                .ok_or_else(|| format!("{kind} {stage}: the car has no such part option"))
        })
        .collect()
}

/// The fitted options in the order they apply (step 1 of the module's order).
pub fn ordered(fitted: &[PartOption]) -> Result<Vec<&PartOption>, String> {
    let mut out: Vec<(usize, &PartOption)> = fitted
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let rank = FITTED_ORDER
                .iter()
                .position(|k| *k == o.kind)
                .unwrap_or(FITTED_ORDER.len() + i);
            (rank, o)
        })
        .collect();
    out.sort_by_key(|x| x.0);
    for w in out.windows(2) {
        if w[0].1.kind == w[1].1.kind {
            return Err(format!(
                "two {} options fitted (stages {} and {}): a kind holds one",
                w[0].1.kind, w[0].1.stage, w[1].1.stage
            ));
        }
    }
    Ok(out.into_iter().map(|x| x.1).collect())
}

/// The row value of a carried path, in the spec's unit (None: the rows hold no value there, or the path is not
/// carried).
pub fn get(r: &CarRowSet, path: &str) -> Option<Value> {
    let n = |x: f64| Some(Value::Number(x));
    let r = &r.parts;
    let (c, rm, e, g, dt, su) = (
        &r.chassis,
        &r.racing_modify,
        &r.engine,
        &r.gear,
        &r.drivetrain,
        &r.suspension,
    );
    match path {
        "body.mass_kg" => n(f64::from(c.mass)),
        "body.inertia.yaw_kgm2" => n(f64::from(c.yaw_inertia) * YAW),
        "body.inertia.roll_kgm2" => n(f64::from(c.roll_inertia) * ROLL),
        "body.ride_height_m.0" => n(f64::from(su.ride_f) * MM),
        "body.ride_height_m.1" => n(f64::from(su.ride_r) * MM),
        "aero.cd" => n(f64::from(rm.cd) * PCT),
        "aero.cl.0" => n(f64::from(rm.cl_f) * PCT),
        "aero.cl.1" => n(f64::from(rm.cl_r) * PCT),
        "engine.torque_curve" => {
            let EngineCurve { rpm, torque: tq } = EngineCurve::of(e);
            let k = usize::from(e.n_points).min(16);
            (k > 0).then(|| {
                Value::Curve(
                    (0..k)
                        .map(|i| [f64::from(rpm[i]) * RPM_100, f64::from(tq[i]) * KGFM_100])
                        .collect(),
                )
            })
        }
        "engine.redline_rpm" => n(f64::from(e.redline) * RPM_100),
        "engine.rev_limit_rpm" => n(f64::from(e.rev_limit) * RPM_100),
        "engine.drag_nm" => n(f64::from(dt.engine_drag) * DRAG),
        "gearbox.ratios" => {
            let l: Vec<Value> = fields::gear_ratios(g)[1..]
                .iter()
                .take(usize::from(g.n_gears))
                .take_while(|x| **x != 0xFFFF)
                .map(|x| Value::Number(f64::from(*x) * RATIO))
                .collect();
            (!l.is_empty()).then_some(Value::List(l))
        }
        "gearbox.final_drive" => n(f64::from(g.final_default) * RATIO),
        "gearbox.clutch.inertia_kgm2" => n(f64::from(dt.engine_inertia) * CLUTCH_INERTIA),
        "brakes.torque_nm.0" => n(f64::from(r.brake.torque_f) * BRAKE_STEP),
        "brakes.torque_nm.1" => n(f64::from(r.brake.torque_r) * BRAKE_STEP),
        "axles.0.camber_rad" => n(f64::from(su.camber_f) * DEG_10),
        "axles.1.camber_rad" => n(f64::from(su.camber_r) * DEG_10),
        // the compound's grip has no spec unit on GT2's rows: the byte itself (only Scale is carried)
        "tires.0.compound.grip" => n(f64::from(r.compound[0].grip)),
        "tires.1.compound.grip" => n(f64::from(r.compound[1].grip)),
        _ => None,
    }
}

/// `x / scale` rounded into `0..=max`; a value outside it is capped and noted.
fn steps(x: f64, scale: f64, max: f64, path: &str, notes: &mut Vec<String>) -> Result<f64, String> {
    let v = (x / scale).round();
    if !v.is_finite() {
        return Err(format!("{x} is not a finite value"));
    }
    if v < 0.0 || v > max {
        notes.push(format!(
            "{path}: {x} is outside GT2's row range (0 to {}); capped",
            max * scale
        ));
    }
    Ok(v.clamp(0.0, max))
}

/// Writes a carried path's value (in the spec's unit) into the rows, rounded to GT2's unit.
fn put(r: &mut CarRowSet, path: &str, v: &Value, notes: &mut Vec<String>) -> Result<(), String> {
    let r = &mut r.parts;
    let mut b8 = |scale: f64| -> Result<u8, String> { Ok(steps(number(v)?, scale, 255.0, path, notes)? as u8) };
    match path {
        "body.inertia.yaw_kgm2" => r.chassis.yaw_inertia = b8(YAW)?,
        "body.inertia.roll_kgm2" => r.chassis.roll_inertia = b8(ROLL)?,
        "body.ride_height_m.0" => writes::ride(&mut r.suspension, 0, b8(MM)?, Hold::Widen),
        "body.ride_height_m.1" => writes::ride(&mut r.suspension, 1, b8(MM)?, Hold::Widen),
        "aero.cd" => r.racing_modify.cd = b8(PCT)?,
        "aero.cl.0" => writes::downforce(&mut r.racing_modify, 0, b8(PCT)?, Hold::Widen),
        "aero.cl.1" => writes::downforce(&mut r.racing_modify, 1, b8(PCT)?, Hold::Widen),
        "engine.redline_rpm" => r.engine.redline = b8(RPM_100)?,
        "engine.rev_limit_rpm" => r.engine.rev_limit = b8(RPM_100)?,
        "engine.drag_nm" => r.drivetrain.engine_drag = b8(DRAG)?,
        "gearbox.clutch.inertia_kgm2" => r.drivetrain.engine_inertia = b8(CLUTCH_INERTIA)?,
        "brakes.torque_nm.0" => r.brake.torque_f = b8(BRAKE_STEP)?,
        "brakes.torque_nm.1" => r.brake.torque_r = b8(BRAKE_STEP)?,
        "axles.0.camber_rad" => writes::camber(&mut r.suspension, 0, b8(DEG_10)?, Hold::Widen),
        "axles.1.camber_rad" => writes::camber(&mut r.suspension, 1, b8(DEG_10)?, Hold::Widen),
        "tires.0.compound.grip" => r.compound[0].grip = b8(1.0)?,
        "tires.1.compound.grip" => r.compound[1].grip = b8(1.0)?,
        "body.mass_kg" => r.chassis.mass = steps(number(v)?, 1.0, 65535.0, path, notes)? as u16,
        "gearbox.final_drive" => {
            let x = steps(number(v)?, RATIO, 65534.0, path, notes)? as u16;
            let g = &mut r.gear;
            (g.final_min, g.final_max, g.final_default) = (g.final_min.min(x), g.final_max.max(x), x);
        }
        "engine.torque_curve" => {
            let Value::Curve(c) = v else {
                return Err(format!("{v:?} is not a curve"));
            };
            if c.is_empty() || c.len() > 16 {
                return Err(format!(
                    "a curve of {} points (GT2's engine row holds 1 to 16)",
                    c.len()
                ));
            }
            let e = &mut r.engine;
            let mut points = Vec::with_capacity(c.len());
            for p in c {
                let rpm = steps(p[0], RPM_100, 255.0, path, notes)? as u8;
                points.push((rpm, steps(p[1], KGFM_100, TORQUE_MAX, path, notes)? as u16));
            }
            // the slots past the curve stay as they are
            writes::curve(e, &points, None);
        }
        "gearbox.ratios" => {
            let Value::List(l) = v else {
                return Err(format!("{v:?} is not a list"));
            };
            if l.is_empty() {
                return Err("no forward gears".to_string());
            }
            // GT2's row holds 7 forward gears: a longer box keeps the first 7, as the presenters' stock rows do
            if l.len() > 7 {
                notes.push(format!(
                    "{path}: {} forward gears; GT2's gear row holds 7, the first 7 are kept",
                    l.len()
                ));
            }
            let mut forward = Vec::with_capacity(7);
            for x in l.iter().take(7) {
                forward.push(steps(number(x)?, RATIO, 65534.0, path, notes)? as u16);
            }
            // reverse stays as it is
            let g = &mut r.gear;
            let reverse = g.ratio0;
            writes::ratios(g, reverse, &forward);
            g.n_gears = l.len().min(7) as u8;
        }
        _ => return Err("not carried to GT2's rows".to_string()),
    }
    Ok(())
}

/// Applies the fitted options to the rows, in the module's order.
pub fn apply(rows: &mut CarRowSet, fitted: &[PartOption]) -> Result<Applied, String> {
    let mut out = Applied::default();
    // (path, value) in the order first changed
    let mut work: Vec<(String, Value)> = Vec::new();
    for o in ordered(fitted)? {
        for op in &o.effect {
            let what = format!("{} {}: {}", o.kind, o.stage, op.path);
            if !CARRIED.contains(&op.path.as_str()) {
                out.notes
                    .push(format!("{what}: not carried to GT2's rows; the operation is skipped"));
                continue;
            }
            if op.path.ends_with("compound.grip") && op.how != How::Scale {
                out.notes.push(format!(
                    "{what}: only a Scale of the compound's grip is carried; the operation is skipped"
                ));
                continue;
            }
            let at = work.iter().position(|w| w.0 == op.path);
            let cur = match at {
                Some(i) => Some(work[i].1.clone()),
                None => get(rows, &op.path),
            };
            if cur.is_none() && op.how != How::Set {
                out.notes.push(format!(
                    "{what}: the rows hold no value there; the operation is skipped"
                ));
                continue;
            }
            let new = changed(cur, op).map_err(|e| format!("{what}: {e}"))?;
            match at {
                Some(i) => work[i].1 = new,
                None => work.push((op.path.clone(), new)),
            }
            out.tuned.push(line(o, op));
        }
    }
    for (path, v) in &work {
        put(rows, path, v, &mut out.notes).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(out)
}

fn line(o: &PartOption, op: &Op) -> String {
    format!("{} {}: {} {:?} {:?}", o.kind, o.stage, op.path, op.how, op.value)
}

#[cfg(test)]
mod tests;
