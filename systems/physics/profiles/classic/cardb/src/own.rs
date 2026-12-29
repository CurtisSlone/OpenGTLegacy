//! Another title's car with parts: the presented car's own
//! rows after `vehicle`'s part options, with what those options cannot carry taken from a GT2 car's row of the same
//! part: ASC, TCS, brake controller, LSD, driveshaft, the springs, dampers, stabilizers and ranges of a suspension,
//! and the full custom gearbox. That is also what opens the car's settings ([`super::settings`]).
//!
//! The GT2 car: the one the presenter filled the car from when its drive layout is the same and it has the part,
//! else the GT2 car of the same layout and kind (road or race) nearest in weight that has it. The weight is the car's
//! stock one, so a weight reduction does not move the ranges of the parts that are on.
//!
//! **The stored set-up.** Such a car keeps GT2's 132-byte block too, but a part's word holds the *stage* fitted (0:
//! stock), not a row index: the car has no rows in GT2's tables. Its settings are read only where the rows open them
//! (a fitted part's, or a race car's own), and not at all from an empty block: that is the stock car.

use ovol::models::records::car::Car;
use ovol::models::records::gt2_rows::{self as rows, CarRows, DbCar};
use vehicle::fit::interp;
use vehicle::fields::{self, StepRange};
use vehicle::{CarRowSet, PartRows, Presented, Presenter};

use super::build::{self, BuildError};
use super::gearbox::GearFillTable;
use super::ids::CarId;
use super::settings::{Ranges, Rows, Setting};
use super::shop::{Item, KINDS, ShopKind, item_row, kind_of};
use super::tune::{PartKind, SetupFlags, Tune};

/// The stage of `kind` the set-up has fitted (0: stock).
pub fn stage(t: &Tune, kind: &ShopKind) -> u8 {
    u8::try_from(t.parts.get(kind.slot)).map_or(0, |s| s.min(kind.stages))
}

/// The parts fitted: kind and stage, in the shop's order.
pub fn fitted(t: &Tune) -> Vec<(&'static str, u8)> {
    KINDS.iter().map(|k| (k.id, stage(t, k))).filter(|(_, s)| *s > 0).collect()
}

/// Puts stage `stage` of `kind` (0: stock) in the set-up's word. As GT2 does, an NA tune takes the turbo kit and
/// the intercooler off, a turbo kit the NA tune.
pub fn put_stage(t: &mut Tune, kind: &ShopKind, stage: u8) {
    if stage > 0 {
        match kind.slot {
            PartKind::NaTune => {
                t.parts.set(PartKind::TurboKit, 0);
                t.parts.set(PartKind::Intercooler, 0);
            }
            PartKind::TurboKit => t.parts.set(PartKind::NaTune, 0),
            _ => {}
        }
    }
    t.parts.set(kind.slot, u16::from(stage));
    if kind.slot == PartKind::TiresFront {
        t.parts.set(PartKind::TiresRear, u16::from(stage));
    }
}

/// A presented car's set-up on its rows `r` (the parts already in them): the stock one, an adjustable gearbox's
/// ratios filled and held (as GT2 does for a garage car), then `stored`'s parts and the settings the rows open.
/// `new`: the part just fitted, whose settings start at its defaults. `ranges`: what the graded parts open further.
pub fn tune_of(
    r: &CarRowSet,
    fill: &GearFillTable,
    stored: &Tune,
    new: Option<PartKind>,
    ranges: Ranges,
) -> Result<Tune, BuildError> {
    let mut t = build::stock_setup_set(r);
    let on = Rows::own(r, fill).with_ranges(ranges);
    if r.parts.gear.stage >= 3 && r.parts.gear.adjustable != 0 {
        on.refill(&mut t)?;
        t.write_back.flags.0 |= SetupFlags::RATIOS_HELD;
    }
    for k in PartKind::ALL {
        t.parts.set(k, stored.parts.get(k));
    }
    if *stored != Tune::default() {
        let kept: Vec<Setting> = Setting::ALL.into_iter().filter(|s| Some(s.part()) != new).collect();
        on.take(&mut t, stored, &kept)?;
    }
    Ok(t)
}

/// Car record `rec` presented with the parts of its stored set-up, and that set-up whole ([`tune_of`]).
pub fn present(
    pr: &Presenter<'_>,
    rec: &Car,
    db: &CarRows,
    fill: &GearFillTable,
    stored: &Tune,
    new: Option<PartKind>,
    ranges: Ranges,
) -> Result<(Presented, Tune), String> {
    let parts = fitted(stored);
    let options = match &rec.tuning {
        Some(t) => vehicle::fitted::options_for(t, parts.iter().copied())?,
        None if parts.is_empty() => Vec::new(),
        None => return Err(format!("{}: no part options in its record", rec.id)),
    };
    let mut p = pr.present_fitted(rec, &options)?;
    for k in open_parts(&mut p, db, &parts) {
        p.notes.push(format!("fitted: {k}: no GT2 car of this layout has a row for it"));
    }
    let t = tune_of(&p.rows, fill, stored, new, ranges).map_err(|e| format!("{}: {e}", rec.id))?;
    Ok((p, t))
}

/// The GT2 car `item`'s row is taken from, for a car of these rows that weighs `mass` kg stock.
fn part_car<'a>(db: &'a CarRows, donor: &str, r: &CarRowSet, mass: u16, item: Item) -> Option<&'a DbCar> {
    let layout = |c: &DbCar| db.drivetrain.get(usize::from(c.part_drivetrain)).map(|d| d.layout);
    let same = |c: &DbCar| layout(c) == Some(r.parts.drivetrain.layout) && item_row(db, c.id, item).is_some();
    let own = CarId::from_code(donor).and_then(|c| build::car_row(db, c.0).ok());
    if let Some(c) = own.filter(|c| same(c)) {
        return Some(c);
    }
    let race = r.car.upgrades_flag != 0;
    let off = |c: &DbCar| {
        let m = db.chassis.get(usize::from(c.part_chassis)).map_or(0, |x| x.mass);
        m.abs_diff(mass)
    };
    db.cars
        .iter()
        .filter(|c| same(c))
        .min_by_key(|c| ((c.upgrades_flag != 0) != race, off(c)))
}

/// `x` times `num / den` (as it is when `den` is 0), in a byte.
fn scaled(x: u8, num: u8, den: u8) -> u8 {
    if den == 0 {
        return x;
    }
    let (x, n, d) = (u32::from(x), u32::from(num), u32::from(den));
    ((x * n + d / 2) / d).min(255) as u8
}

/// `lo..hi` around `def` moved to `own` (inside `least..=most`).
fn moved(own: u8, [lo, hi, def]: [u8; 3], least: u8, most: u8) -> [u8; 2] {
    let at = |x: u8| {
        let v = i32::from(own) + i32::from(x) - i32::from(def);
        v.clamp(i32::from(least), i32::from(most)) as u8
    };
    [at(lo).min(own), at(hi).max(own)]
}

/// The spring position whose rate is `own`'s rate times the rate of position `new` over position `old`'s (GT2's
/// map: 1.6 + (position - 10) x 6.9 / 245 kgf/mm).
fn spring(own: u8, new: u8, old: u8) -> u8 {
    let rate = |p: u8| 1.6 + (f64::from(p) - 10.0) * 6.9 / 245.0;
    let k = rate(own) * rate(new) / rate(old).max(0.1);
    (10.0 + (k - 1.6) * 245.0 / 6.9).round().clamp(0.0, 255.0) as u8
}

/// Puts the fitted parts' rows in a presented car's set (see the module): `parts` is [`fitted`]'s list. Returns the
/// kinds no GT2 car has a row for (their options' effects stay).
pub fn open_parts(p: &mut Presented, db: &CarRows, parts: &[(&'static str, u8)]) -> Vec<&'static str> {
    let mut missing = Vec::new();
    // (the rows' weight has the parts' reductions in it)
    let stock_mass = p.spec.spec.body.mass_kg;
    let mass = stock_mass.map_or(p.rows.parts.chassis.mass, |m| m.round().clamp(1.0, 65_535.0) as u16);
    for &(id, stage) in parts {
        let Some((kind, item)) = kind_of(id).zip(Item::of(id, stage)) else { continue };
        let needs_row = matches!(
            kind.slot,
            PartKind::Asc
                | PartKind::Tcs
                | PartKind::BrakeController
                | PartKind::Lsd
                | PartKind::PropellerShaft
                | PartKind::Suspension
                | PartKind::Gear
        );
        if !needs_row {
            continue;
        }
        let car = part_car(db, &p.donor, &p.rows, mass, item);
        let at = car.and_then(|c| Some((c, usize::from(item_row(db, c.id, item)?))));
        let r = &mut p.rows.parts;
        let done = at.and_then(|(c, i)| {
            match kind.slot {
                PartKind::Asc => r.asc = *db.asc.get(i)?,
                PartKind::Tcs => r.tcs = *db.tcs.get(i)?,
                PartKind::BrakeController => r.brake_controller = *db.brake_controller.get(i)?,
                PartKind::Lsd => r.lsd = *db.lsd.get(i)?,
                PartKind::PropellerShaft => r.propeller_shaft = *db.propeller_shaft.get(i)?,
                PartKind::Suspension => {
                    let stock = db.suspension.get(usize::from(c.part_suspension))?;
                    suspension(&mut r.suspension, db.suspension.get(i)?, stock);
                }
                PartKind::Gear => gearbox(r, db.gear.get(i)?),
                _ => {}
            }
            Some(())
        });
        if done.is_none() {
            missing.push(id);
        }
    }
    missing
}

/// Stage row `new` of a GT2 car whose stock row is `old`, on the car's own row `su` (its ride height and camber
/// already changed by the part's option): the ranges stand around the car's own values as they stand around the GT2
/// car's, and the springs, damper forces and stabilizers change by the same factor.
fn suspension(su: &mut rows::DbSuspension, new: &rows::DbSuspension, old: &rows::DbSuspension) {
    su.stage = new.stage;
    [su.ride_min_f, su.ride_max_f] = moved(su.ride_f, [new.ride_min_f, new.ride_max_f, new.ride_f], 40, 255);
    [su.ride_min_r, su.ride_max_r] = moved(su.ride_r, [new.ride_min_r, new.ride_max_r, new.ride_r], 40, 255);
    [su.camber_min_f, su.camber_max_f] = moved(su.camber_f, [new.camber_min_f, new.camber_max_f, new.camber_f], 0, 255);
    [su.camber_min_r, su.camber_max_r] = moved(su.camber_r, [new.camber_min_r, new.camber_max_r, new.camber_r], 0, 255);
    (su.toe_min_f, su.toe_max_f) = (new.toe_min_f, new.toe_max_f);
    (su.toe_min_r, su.toe_max_r) = (new.toe_min_r, new.toe_max_r);
    su.spring_f = spring(su.spring_f, new.spring_f, old.spring_f);
    su.spring_r = spring(su.spring_r, new.spring_r, old.spring_r);
    [su.spring_min_f, su.spring_max_f] =
        moved(su.spring_f, [new.spring_min_f, new.spring_max_f, new.spring_f], 17, 255);
    [su.spring_min_r, su.spring_max_r] =
        moved(su.spring_r, [new.spring_min_r, new.spring_max_r, new.spring_r], 17, 255);
    // a damper or a stabilizer: the car's stock value is its row's low end (a one-step row), or its default
    // step's. Both of a damper's ends are read on the car's own step count before the new one goes in
    let end = |own: StepRange, own_steps: u8, new: StepRange, old: StepRange, old_steps: u8| {
        let own = interp(own.min, own.max, own_steps, own.default);
        let old = interp(old.min, old.max, old_steps, old.default);
        StepRange { min: scaled(new.min, own, old), max: scaled(new.max, own, old), default: new.default }
    };
    let (mut d, to, from) = (fields::dampers(su), fields::dampers(new), fields::dampers(old));
    for k in 0..4 {
        let steps = d[k].steps;
        d[k].low = end(d[k].low, steps, to[k].low, from[k].low, from[k].steps);
        d[k].high = end(d[k].high, steps, to[k].high, from[k].high, from[k].steps);
        d[k].steps = to[k].steps;
    }
    fields::set_dampers(su, d);
    let (mut st, to, from) = (fields::stabilizers(su), fields::stabilizers(new), fields::stabilizers(old));
    for k in 0..2 {
        st[k].range = end(st[k].range, st[k].steps, to[k].range, from[k].range, from[k].steps);
        st[k].steps = to[k].steps;
    }
    fields::set_stabilizers(su, st);
}

/// A gearbox stage: the close boxes are their option's ratios; the full custom box (stage 3) can be set, with the
/// GT2 row's final drive range around the car's own and an auto setting that keeps the car's top gear about where it
/// was.
fn gearbox(r: &mut PartRows, new: &rows::DbGear) {
    r.gear.stage = new.stage;
    if new.stage < 3 {
        return;
    }
    let g = r.gear;
    let of = |x: u16| {
        let (own, def) = (u32::from(g.final_default), u32::from(new.final_default.max(1)));
        ((own * u32::from(x) + def / 2) / def).min(32_767) as u16
    };
    let (lo, hi) = (of(new.final_min), of(new.final_max));
    let top = top_speed_kmh(r, fields::gear_ratios(&g)[usize::from(g.n_gears.clamp(1, 7))]);
    let level = top.map_or(new.auto_level, |v| (v / 10.0).round().clamp(1.0, 254.0) as u8);
    let g = &mut r.gear;
    (g.final_min, g.final_max) = (lo.min(g.final_default), hi.max(g.final_default));
    g.adjustable = 1;
    (g.auto_min, g.auto_max) = (new.auto_min, new.auto_max.max(new.auto_min));
    g.auto_level = level.clamp(g.auto_min, g.auto_max);
}

/// The speed at the rev limit in a gear of ratio `ratio` (x1000) with the car's final drive and rear tires.
fn top_speed_kmh(r: &PartRows, ratio: u16) -> Option<f64> {
    if matches!(ratio, 0 | 0xFFFF) || r.gear.final_default == 0 {
        return None;
    }
    let total = f64::from(ratio) / 1000.0 * f64::from(r.gear.final_default) / 1000.0;
    Some(speed_kmh(f64::from(r.engine.rev_limit) * 100.0, total, &r.tire_size[1]))
}

/// The speed of a tire of size `s` at `rpm` engine turns through a total ratio `total`.
pub fn speed_kmh(rpm: f64, total: f64, s: &rows::DbTireSize) -> f64 {
    // width code x 10 + 5 mm, profile in 5 % steps, rim in inches
    let side = (f64::from(s.width) * 10.0 + 5.0) / 1000.0 * f64::from(s.profile) * 0.05;
    let radius = f64::from(s.rim) * 0.0254 / 2.0 + side;
    rpm / total / 60.0 * std::f64::consts::TAU * radius * 3.6
}

#[cfg(test)]
mod tests;
