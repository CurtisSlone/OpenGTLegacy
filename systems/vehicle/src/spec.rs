//! The car's spec through its decorators: [`RecordSpec`] (the record as stored), [`Filled`] (each `None`
//! filled from the donor GT2 car's spec, the record left as it is) and [`Tuned`] (the fitted part options'
//! operations, Set / Scale / Add, in the part kinds' order). `Tuned` carries the car's stock options. The options a
//! player fits (the career's parts) do not go through these layers: they act on the presented car's GT2 rows
//! ([`crate::fitted`]), because the presenters' import rules do not carry every spec value to the rows.

use ovol::models::records::car::{Car, CarKind};
use ovol::models::records::paths::Paths;
use ovol::models::records::spec::{self, CarSpec};
use ovol::models::records::tuning::{How, Op, PartOption, PartRef, Tuning};
use ovol::models::records::value::Value;

/// The spec a presenter reads: the values, the car's kind and what each layer did.
#[derive(Clone, Debug, PartialEq)]
pub struct VehicleSpec {
    pub spec: CarSpec,
    /// The car's kind (the record's; a missing kind is filled, see `filled`).
    pub kind: CarKind,
    /// The paths [`Filled`] filled, with where from.
    pub filled: Vec<String>,
    /// The operations [`Tuned`] applied (`kind: path how value`).
    pub tuned: Vec<String>,
}

impl VehicleSpec {
    /// Whether `path` (a leaf or a whole value, `engine.turbo`) holds the record's value, not one [`Filled`] took
    /// from the donor.
    pub fn from_record(&self, path: &str) -> bool {
        !self.filled.iter().any(|p| p.split(':').next() == Some(path))
    }
}

/// A layer of the spec.
pub trait SpecLayer {
    fn vehicle_spec(&self) -> Result<VehicleSpec, String>;
}

/// The record's spec as stored.
pub struct RecordSpec<'a> {
    pub car: &'a Car,
}

impl SpecLayer for RecordSpec<'_> {
    fn vehicle_spec(&self) -> Result<VehicleSpec, String> {
        Ok(VehicleSpec {
            spec: self.car.spec.clone(),
            kind: self.car.description.kind.unwrap_or(CarKind::Road),
            filled: if self.car.description.kind.is_none() {
                vec!["description.kind: the record has none; road".to_string()]
            } else {
                Vec::new()
            },
            tuned: Vec::new(),
        })
    }
}

/// The inner layer with every `None` filled from `from` (the donor GT2 car's spec, in the same units). Values the
/// inner layer has are never changed; nothing is written back to the record.
pub struct Filled<S> {
    pub inner: S,
    pub from: CarSpec,
    /// The donor's content ID (for the notes).
    pub donor: String,
}

impl<S: SpecLayer> SpecLayer for Filled<S> {
    fn vehicle_spec(&self) -> Result<VehicleSpec, String> {
        let mut v = self.inner.vehicle_spec()?;
        let mut paths = Vec::new();
        fill_spec(&mut v.spec, &self.from, &mut paths);
        v.filled
            .extend(paths.into_iter().map(|p| format!("{p}: from {}", self.donor)));
        Ok(v)
    }
}

fn f<T: Clone>(d: &mut Option<T>, s: &Option<T>, path: &str, out: &mut Vec<String>) {
    if d.is_none() && s.is_some() {
        *d = s.clone();
        out.push(path.to_string());
    }
}

/// Fills each `None` of `d` from `s` (whole values: a `Some` is never merged into), listing the paths filled.
pub fn fill_spec(d: &mut CarSpec, s: &CarSpec, out: &mut Vec<String>) {
    let (b, sb) = (&mut d.body, &s.body);
    f(&mut b.length_m, &sb.length_m, "body.length_m", out);
    f(&mut b.width_m, &sb.width_m, "body.width_m", out);
    f(&mut b.height_m, &sb.height_m, "body.height_m", out);
    f(&mut b.wheelbase_m, &sb.wheelbase_m, "body.wheelbase_m", out);
    f(&mut b.mass_kg, &sb.mass_kg, "body.mass_kg", out);
    f(&mut b.front_weight, &sb.front_weight, "body.front_weight", out);
    f(&mut b.box_m, &sb.box_m, "body.box_m", out);
    f(
        &mut b.inertia.yaw_kgm2,
        &sb.inertia.yaw_kgm2,
        "body.inertia.yaw_kgm2",
        out,
    );
    f(
        &mut b.inertia.pitch_kgm2,
        &sb.inertia.pitch_kgm2,
        "body.inertia.pitch_kgm2",
        out,
    );
    f(
        &mut b.inertia.roll_kgm2,
        &sb.inertia.roll_kgm2,
        "body.inertia.roll_kgm2",
        out,
    );
    f(&mut b.cg_height_m, &sb.cg_height_m, "body.cg_height_m", out);
    for k in 0..2 {
        f(&mut b.track_m[k], &sb.track_m[k], &format!("body.track_m.{k}"), out);
        f(
            &mut b.ride_height_m[k],
            &sb.ride_height_m[k],
            &format!("body.ride_height_m.{k}"),
            out,
        );
        f(
            &mut b.chassis_grip[k],
            &sb.chassis_grip[k],
            &format!("body.chassis_grip.{k}"),
            out,
        );
    }
    let (a, sa) = (&mut d.aero, &s.aero);
    f(&mut a.cd, &sa.cd, "aero.cd", out);
    f(&mut a.cl[0], &sa.cl[0], "aero.cl.0", out);
    f(&mut a.cl[1], &sa.cl[1], "aero.cl.1", out);
    f(&mut a.frontal_area_m2, &sa.frontal_area_m2, "aero.frontal_area_m2", out);
    let (e, se) = (&mut d.engine, &s.engine);
    f(&mut e.idle_rpm, &se.idle_rpm, "engine.idle_rpm", out);
    f(&mut e.redline_rpm, &se.redline_rpm, "engine.redline_rpm", out);
    f(&mut e.rev_limit_rpm, &se.rev_limit_rpm, "engine.rev_limit_rpm", out);
    f(&mut e.torque_curve, &se.torque_curve, "engine.torque_curve", out);
    f(&mut e.drag_nm, &se.drag_nm, "engine.drag_nm", out);
    f(&mut e.shift_rpm, &se.shift_rpm, "engine.shift_rpm", out);
    f(
        &mut e.power_multiplier,
        &se.power_multiplier,
        "engine.power_multiplier",
        out,
    );
    f(
        &mut e.turbo_low_rpm_power,
        &se.turbo_low_rpm_power,
        "engine.turbo_low_rpm_power",
        out,
    );
    f(&mut e.turbo, &se.turbo, "engine.turbo", out);
    let (r, sr) = (&mut e.rated, &se.rated);
    f(&mut r.power_w, &sr.power_w, "engine.rated.power_w", out);
    f(&mut r.power_rpm, &sr.power_rpm, "engine.rated.power_rpm", out);
    f(&mut r.torque_nm, &sr.torque_nm, "engine.rated.torque_nm", out);
    f(&mut r.torque_rpm, &sr.torque_rpm, "engine.rated.torque_rpm", out);
    f(
        &mut r.displacement_cc,
        &sr.displacement_cc,
        "engine.rated.displacement_cc",
        out,
    );
    let (g, sg) = (&mut d.gearbox, &s.gearbox);
    f(&mut g.ratios, &sg.ratios, "gearbox.ratios", out);
    f(&mut g.reverse, &sg.reverse, "gearbox.reverse", out);
    f(&mut g.final_drive, &sg.final_drive, "gearbox.final_drive", out);
    f(&mut g.adjustable, &sg.adjustable, "gearbox.adjustable", out);
    f(&mut g.auto_level_kmh, &sg.auto_level_kmh, "gearbox.auto_level_kmh", out);
    f(&mut g.top_speed_kmh, &sg.top_speed_kmh, "gearbox.top_speed_kmh", out);
    let (c, sc) = (&mut g.clutch, &sg.clutch);
    f(
        &mut c.inertia_kgm2,
        &sc.inertia_kgm2,
        "gearbox.clutch.inertia_kgm2",
        out,
    );
    f(&mut c.release_rpm, &sc.release_rpm, "gearbox.clutch.release_rpm", out);
    f(&mut c.engage_rpm, &sc.engage_rpm, "gearbox.clutch.engage_rpm", out);
    f(&mut c.torque_nm, &sc.torque_nm, "gearbox.clutch.torque_nm", out);
    f(&mut c.kind_raw, &sc.kind_raw, "gearbox.clutch.kind_raw", out);
    let (t, st) = (&mut d.drivetrain, &s.drivetrain);
    f(&mut t.layout, &st.layout, "drivetrain.layout", out);
    f(&mut t.awd_mode_raw, &st.awd_mode_raw, "drivetrain.awd_mode_raw", out);
    f(&mut t.center_split, &st.center_split, "drivetrain.center_split", out);
    for k in 0..2 {
        f(
            &mut t.wheel_inertia_kgm2[k],
            &st.wheel_inertia_kgm2[k],
            &format!("drivetrain.wheel_inertia_kgm2.{k}"),
            out,
        );
        f(
            &mut t.drive_inertia_kgm2[k],
            &st.drive_inertia_kgm2[k],
            &format!("drivetrain.drive_inertia_kgm2.{k}"),
            out,
        );
        f(&mut d.diffs[k], &s.diffs[k], &format!("diffs.{k}"), out);
        f(
            &mut d.brakes.torque_nm[k],
            &s.brakes.torque_nm[k],
            &format!("brakes.torque_nm.{k}"),
            out,
        );
        f(
            &mut d.brakes.controller_gain[k],
            &s.brakes.controller_gain[k],
            &format!("brakes.controller_gain.{k}"),
            out,
        );
    }
    f(
        &mut d.brakes.handbrake_nm,
        &s.brakes.handbrake_nm,
        "brakes.handbrake_nm",
        out,
    );
    let (w, sw) = (&mut d.steering, &s.steering);
    f(&mut w.max_angle_rad, &sw.max_angle_rad, "steering.max_angle_rad", out);
    f(&mut w.angle_b_rad, &sw.angle_b_rad, "steering.angle_b_rad", out);
    f(
        &mut w.rate_limit_radps,
        &sw.rate_limit_radps,
        "steering.rate_limit_radps",
        out,
    );
    f(&mut w.bands, &sw.bands, "steering.bands", out);
    for k in 0..2 {
        let (x, sx) = (&mut d.axles[k], &s.axles[k]);
        let p = |n: &str| format!("axles.{k}.{n}");
        f(&mut x.spring_index, &sx.spring_index, &p("spring_index"), out);
        f(&mut x.spring_npm, &sx.spring_npm, &p("spring_npm"), out);
        f(&mut x.stabilizer_step, &sx.stabilizer_step, &p("stabilizer_step"), out);
        f(
            &mut x.bump_rubber_step,
            &sx.bump_rubber_step,
            &p("bump_rubber_step"),
            out,
        );
        f(&mut x.unsprung_kg, &sx.unsprung_kg, &p("unsprung_kg"), out);
        f(&mut x.bound, &sx.bound, &p("bound"), out);
        f(&mut x.rebound, &sx.rebound, &p("rebound"), out);
        f(
            &mut x.damper_speed_scale,
            &sx.damper_speed_scale,
            &p("damper_speed_scale"),
            out,
        );
        f(&mut x.camber_rad, &sx.camber_rad, &p("camber_rad"), out);
        f(&mut x.toe_rad, &sx.toe_rad, &p("toe_rad"), out);
        f(&mut x.bump_travel_m, &sx.bump_travel_m, &p("bump_travel_m"), out);
        f(&mut x.droop_travel_m, &sx.droop_travel_m, &p("droop_travel_m"), out);
        let (y, sy) = (&mut d.tires[k], &s.tires[k]);
        let p = |n: &str| format!("tires.{k}.{n}");
        f(&mut y.size.width_m, &sy.size.width_m, &p("size.width_m"), out);
        f(&mut y.size.aspect, &sy.size.aspect, &p("size.aspect"), out);
        f(&mut y.size.rim_m, &sy.size.rim_m, &p("size.rim_m"), out);
        f(&mut y.radius_m, &sy.radius_m, &p("radius_m"), out);
        match (&mut y.compound, &sy.compound) {
            (Some(c), Some(sc)) => {
                f(&mut c.grip, &sc.grip, &p("compound.grip"), out);
                f(&mut c.lateral, &sc.lateral, &p("compound.lateral"), out);
                f(&mut c.slip, &sc.slip, &p("compound.slip"), out);
                f(&mut c.load, &sc.load, &p("compound.load"), out);
                f(&mut c.camber, &sc.camber, &p("compound.camber"), out);
                f(&mut c.side_slide, &sc.side_slide, &p("compound.side_slide"), out);
                f(
                    &mut c.side_slide_factor,
                    &sc.side_slide_factor,
                    &p("compound.side_slide_factor"),
                    out,
                );
            }
            (c, sc) => f(c, sc, &p("compound"), out),
        }
    }
    f(&mut d.surface_grip, &s.surface_grip, "surface_grip", out);
    f(&mut d.assists, &s.assists, "assists", out);
}

/// The inner layer with the fitted part options' operations applied: each stock part's option in `order` (the
/// part kinds' order), its operations in their stored order.
pub struct Tuned<S> {
    pub inner: S,
    /// The fitted options, in the part kinds' order.
    pub fitted: Vec<PartOption>,
}

impl<S: SpecLayer> SpecLayer for Tuned<S> {
    fn vehicle_spec(&self) -> Result<VehicleSpec, String> {
        let mut v = self.inner.vehicle_spec()?;
        for o in &self.fitted {
            for op in &o.effect {
                apply(&mut v.spec, op).map_err(|e| format!("{} {}: {e}", o.kind, op.path))?;
                v.tuned
                    .push(format!("{}: {} {:?} {:?}", o.kind, op.path, op.how, op.value));
            }
        }
        Ok(v)
    }
}

/// The stock option of each kind the car's tuning names (own options only; another owner's or a shared table's
/// option is listed in `skipped`), in `kind_order` (kinds not in it after, in the stored order).
pub fn stock_options(t: &Tuning, kind_order: &[&str], skipped: &mut Vec<String>) -> Vec<PartOption> {
    let mut out: Vec<(usize, PartOption)> = Vec::new();
    for (i, s) in t.stock.iter().enumerate() {
        let PartRef::Own(n) = &s.part else {
            skipped.push(format!("{}: {:?} (not the car's own option)", s.kind, s.part));
            continue;
        };
        let Some(o) = t.parts.iter().filter(|o| o.kind == s.kind).nth(*n as usize) else {
            skipped.push(format!("{}: own option {n} missing", s.kind));
            continue;
        };
        let rank = kind_order
            .iter()
            .position(|k| *k == s.kind)
            .unwrap_or(kind_order.len() + i);
        out.push((rank, o.clone()));
    }
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

/// A tunable path's current value as a number, a curve or a list.
fn get(s: &CarSpec, path: &str) -> Result<Option<Value>, String> {
    let n = |x: Option<f64>| Ok(x.map(Value::Number));
    let axle = |p: &str| -> Option<usize> { p.parse().ok().filter(|k| *k < 2) };
    let parts: Vec<&str> = path.split('.').collect();
    match parts.as_slice() {
        ["body", "mass_kg"] => n(s.body.mass_kg),
        ["body", "front_weight"] => n(s.body.front_weight),
        ["body", "cg_height_m"] => n(s.body.cg_height_m),
        ["body", "track_m", k] => n(axle(k).and_then(|k| s.body.track_m[k])),
        ["body", "ride_height_m", k] => n(axle(k).and_then(|k| s.body.ride_height_m[k])),
        ["body", "chassis_grip", k] => n(axle(k).and_then(|k| s.body.chassis_grip[k])),
        ["body", "inertia", "yaw_kgm2"] => n(s.body.inertia.yaw_kgm2),
        ["body", "inertia", "pitch_kgm2"] => n(s.body.inertia.pitch_kgm2),
        ["body", "inertia", "roll_kgm2"] => n(s.body.inertia.roll_kgm2),
        ["aero", "cd"] => n(s.aero.cd),
        ["aero", "cl", k] => n(axle(k).and_then(|k| s.aero.cl[k])),
        ["engine", "torque_curve"] => Ok(s.engine.torque_curve.clone().map(Value::Curve)),
        ["engine", "redline_rpm"] => n(s.engine.redline_rpm),
        ["engine", "rev_limit_rpm"] => n(s.engine.rev_limit_rpm),
        ["engine", "drag_nm"] => n(s.engine.drag_nm),
        ["engine", "power_multiplier"] => n(s.engine.power_multiplier),
        ["engine", "turbo", "gauge_max"] => n(s.engine.turbo.as_ref().and_then(|t| t.gauge_max)),
        ["gearbox", "ratios"] => Ok(s
            .gearbox
            .ratios
            .clone()
            .map(|r| Value::List(r.into_iter().map(Value::Number).collect()))),
        ["gearbox", "final_drive"] => n(s.gearbox.final_drive),
        ["gearbox", "clutch", "inertia_kgm2"] => n(s.gearbox.clutch.inertia_kgm2),
        ["gearbox", "clutch", "torque_nm"] => n(s.gearbox.clutch.torque_nm),
        ["drivetrain", "center_split"] => n(s.drivetrain.center_split),
        ["brakes", "torque_nm", k] => n(axle(k).and_then(|k| s.brakes.torque_nm[k])),
        ["steering", "max_angle_rad"] => n(s.steering.max_angle_rad),
        ["steering", "rate_limit_radps"] => n(s.steering.rate_limit_radps),
        ["axles", k, "spring_npm"] => n(axle(k).and_then(|k| s.axles[k].spring_npm)),
        ["axles", k, "toe_rad"] => n(axle(k).and_then(|k| s.axles[k].toe_rad)),
        ["axles", k, "camber_rad"] => n(axle(k).and_then(|k| s.axles[k].camber_rad)),
        ["axles", k, "bump_travel_m"] => n(axle(k).and_then(|k| s.axles[k].bump_travel_m)),
        ["tires", k, "compound", "grip"] => n(axle(k).and_then(|k| s.tires[k].compound.as_ref()?.grip)),
        _ => Err("not a tunable path".to_string()),
    }
}

pub(crate) fn number(v: &Value) -> Result<f64, String> {
    match v {
        Value::Number(x) => Ok(*x),
        Value::Int(i) => Ok(*i as f64),
        _ => Err(format!("{v:?} is not a number")),
    }
}

/// The value an operation gives from the current one. Scale and Add act on a number, every item of a list, or a
/// curve's y values; Set replaces the value (a Scale or Add on a value that is not there is an error).
pub fn changed(cur: Option<Value>, op: &Op) -> Result<Value, String> {
    match op.how {
        How::Set => Ok(op.value.clone()),
        How::Scale | How::Add => {
            let k = number(&op.value)?;
            let g = |x: f64| if op.how == How::Scale { x * k } else { x + k };
            match cur {
                None => Err("no value to change".to_string()),
                Some(Value::Curve(c)) => Ok(Value::Curve(c.into_iter().map(|p| [p[0], g(p[1])]).collect())),
                Some(Value::List(l)) => Ok(Value::List(
                    l.iter()
                        .map(|x| number(x).map(|x| Value::Number(g(x))))
                        .collect::<Result<_, _>>()?,
                )),
                Some(v) => Ok(Value::Number(g(number(&v)?))),
            }
        }
    }
}

/// One operation on the spec ([`changed`] on the path's value).
pub fn apply(s: &mut CarSpec, op: &Op) -> Result<(), String> {
    if spec::tunable(&op.path).is_none() {
        return Err("not a tunable path".to_string());
    }
    let cur = if op.how == How::Set { None } else { get(s, &op.path)? };
    let new = changed(cur, op)?;
    s.set(&op.path, &new).map_err(|e| format!("{e:?}"))
}

#[cfg(test)]
mod tests;
