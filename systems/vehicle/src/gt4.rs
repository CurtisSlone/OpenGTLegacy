//! GT4 cars on GT2's rows: the donor GT2 car's stock rows, rewritten from the car's filled spec by GT4's
//! rules.

use ovol::models::records::car::{Car, CarKind};
use ovol::models::records::gt2_rows as r;
use ovol::models::records::spec::CarSpec;

use crate::base::Gt2Base;
use crate::fields::{self, StabilizerRow};
use crate::gt2::{self, BRAKE_STEP, DEG_10, MM, PCT, RATIO, RPM_10, RPM_100, need, u8_, u16_};
use crate::rows::CarRowSet;
use crate::spec::VehicleSpec;
use crate::writes::{self, Hold, TurboRule};

/// The road and race donors.
pub const ROAD_DONOR: &str = "uv12n";
pub const RACE_DONOR: &str = "t2g9r";
/// GT4's wheel inertia over GT2's byte.
pub const WHEEL_INERTIA_DIV: f64 = 17.5;

/// GT2's chassis grip byte (%) from the record's grip. The record holds GT4's grip as GT4's race reads it,
/// `((raw - 900) mod 256 + 900) / 1000`; GT2's byte is the stored per mille `raw / 10`. The raw is the
/// candidate, `x` or `x - 256`, that is a whole %.
pub fn grip_byte(g: f64) -> u8 {
    let x = (g * 1000.0).round() as i64;
    let raw = if x % 10 != 0 && (x - 256) % 10 == 0 { x - 256 } else { x };
    (raw / 10).clamp(0, 255) as u8
}

/// The donor: the GT2 twin (same wheelbase, length, catalog PS and layout), else the kind's donor.
pub fn donor(base: &Gt2Base, car: &Car, notes: &mut Vec<String>) -> String {
    let race = car.description.kind == Some(CarKind::Race);
    match base.twin_of(&car.spec) {
        Some(t) => {
            notes.push(format!("donor {t}: same wheelbase, length and catalog PS (twin)"));
            t.to_string()
        }
        None => {
            let d = if race { RACE_DONOR } else { ROAD_DONOR };
            notes.push(format!("donor {d}: the {} donor", if race { "race" } else { "road" }));
            d.to_string()
        }
    }
}

/// The engine row's curve (capped at [`gt2::TORQUE_MAX`]; the slots past the curve keep the donor's filler),
/// idle, redline, rev limit and power multiplier.
fn engine(e: &mut r::DbEngine, s: &CarSpec) -> Result<(), String> {
    let en = &s.engine;
    let curve = en.torque_curve.as_ref().ok_or("engine.torque_curve: no value")?;
    if curve.is_empty() {
        return Err("engine.torque_curve: no points".into());
    }
    let points: Vec<(u8, u16)> = curve
        .iter()
        .take(16)
        .map(|p| {
            let (rpm, torque) = gt2::curve_point(p);
            (rpm, torque.min(gt2::TORQUE_MAX as u16))
        })
        .collect();
    writes::curve(e, &points, None);
    e.idle = u8_(need(en.idle_rpm, "engine.idle_rpm")?, RPM_10);
    e.redline = u8_(need(en.redline_rpm, "engine.redline_rpm")?, RPM_100);
    e.rev_limit = u8_(need(en.rev_limit_rpm, "engine.rev_limit_rpm")?, RPM_100);
    if let Some(p) = en.power_multiplier {
        e.power_mult = u8_(p, PCT);
    }
    Ok(())
}

/// The gear row's ratios (reverse, then up to 7 forward: a longer box keeps the first 7), final drive, gear
/// count and the adjustable flag when the spec has one.
fn gears(g: &mut r::DbGear, s: &CarSpec) -> Result<(), String> {
    let gb = &s.gearbox;
    let fwd = gb.ratios.as_ref().ok_or("gearbox.ratios: no value")?;
    let forward: Vec<u16> = fwd.iter().take(7).map(|x| u16_(*x, RATIO)).collect();
    writes::ratios(g, u16_(need(gb.reverse, "gearbox.reverse")?, RATIO), &forward);
    writes::final_drive(g, u16_(need(gb.final_drive, "gearbox.final_drive")?, RATIO));
    g.n_gears = forward.len() as u8;
    if let Some(a) = gb.adjustable {
        g.adjustable = u8::from(a);
    }
    Ok(())
}

/// The donor's rows rewritten from the filled spec.
pub fn rows(
    base: &Gt2Base,
    car: &Car,
    v: &VehicleSpec,
    donor: &str,
    own: u32,
    notes: &mut Vec<String>,
) -> Result<CarRowSet, String> {
    let s = &v.spec;
    let gear_count = car.facts.as_ref().and_then(|f| f.gear_count);
    let race = v.kind == CarKind::Race;
    let mut set = CarRowSet::of_donor(&base.rows, base.car(donor)?, own, Some(race))?;
    let p = &mut set.parts;
    let track = [
        need(s.body.track_m[0], "body.track_m.0")?,
        need(s.body.track_m[1], "body.track_m.1")?,
    ];
    if track.contains(&0.0) {
        return Err(format!("track {track:?} m: a three-wheeler (GT2 needs four wheels)"));
    }
    let layout = gt2::layout_byte(need(s.drivetrain.layout, "drivetrain.layout")?);
    let mass = need(s.body.mass_kg, "body.mass_kg")?;

    // body: the grip is the record's, the downforce GT2's of the layout
    writes::chassis(&mut p.chassis, s, mass, Some(grip_byte))?;
    let rm = &mut p.racing_modify;
    rm.cd = u8_(need(s.aero.cd, "aero.cd")?, PCT);
    let cl = base
        .cl_by_layout
        .get(&layout)
        .copied()
        .ok_or("no GT2 road car of this layout")?;
    writes::downforce(rm, 0, cl[0], Hold::Pin);
    writes::downforce(rm, 1, cl[1], Hold::Pin);
    writes::track_width(rm, track, need(s.body.width_m, "body.width_m")?);

    // engine (the clutch release is the record's engage speed)
    engine(&mut p.engine, s)?;
    let peak = s.engine.torque_curve.iter().flatten().map(|p| p[1]).fold(0.0, f64::max);
    if peak / gt2::KGFM_100 > gt2::TORQUE_MAX {
        notes.push(format!("torque {peak:.0} N.m: GT2's engine code holds 1311.5 N.m, the curve is capped there"));
    }
    if let Some(e) = s.gearbox.clutch.engage_rpm {
        p.engine.clutch_release = u8_(e, RPM_10);
    }
    // the record's stock turbo into the stock turbo kit row; none: the donor's row
    match s.engine.turbo.as_ref().filter(|_| v.from_record("engine.turbo")) {
        Some(t) => writes::turbo(&mut p.turbo, t, TurboRule::Gated { stage2_whole: true }),
        None => notes.push("turbo: no TURBINEKIT row in the record; the donor's".into()),
    }

    // gearbox
    gears(&mut p.gear, s)?;
    let g = &mut p.gear;
    if s.gearbox.adjustable == Some(true) {
        let ts = s.gearbox.top_speed_kmh.unwrap_or([0.0; 3]);
        // GT4 sets this box's ratios from its top speed setting: the record stores none (or zeros). The gear count
        // is the record's (`Car.facts`); a record without it keeps the filled ratios' (the donor's), noted
        let filled =
            !v.from_record("gearbox.ratios") || s.gearbox.ratios.as_ref().is_some_and(|r| r.iter().all(|x| *x == 0.0));
        if filled {
            match gear_count {
                Some(n) => g.n_gears = n.min(7),
                None => notes.push(format!(
                    "gear count {}: the record has no ratios and no gear count; the donor's count",
                    g.n_gears
                )),
            }
        }
        let d = ts[2].min(2540.0);
        let (lo, hi) = (ts[0], ts[1].min(2540.0));
        let (lo, hi) = if lo > 0.0 && lo <= d && hi >= d {
            (lo, hi)
        } else {
            (d, d)
        };
        (g.auto_min, g.auto_max, g.auto_level) = (u8_(lo, 10.0), u8_(hi, 10.0), u8_(d, 10.0));
        if filled {
            // the driven tire's radius from GT2's size code (the width code's `10 code +
            // 5` mm and the whole-inch rim, the record's aspect), as GT2's box fill sees the tire
            let axle = usize::from(layout != 1);
            let t = &s.tires[axle].size;
            let aspect = need(t.aspect, "tires.aspect")?;
            let z = gt2::tire_size(need(t.width_m, "tires.width_m")?, aspect, need(t.rim_m, "tires.rim_m")?)?;
            let radius = f64::from(z.rim) * gt2::INCH / 2.0 + f64::from(u32::from(z.width) * 10 + 5) * MM * aspect;
            let rev = need(s.engine.rev_limit_rpm, "engine.rev_limit_rpm")?;
            let fin = need(s.gearbox.final_drive, "gearbox.final_drive")?;
            let n = gear_count.unwrap_or(g.n_gears);
            match gt2::gear_fill(n, ts[2], rev, fin, radius) {
                Some(r) => {
                    let mut slots = fields::gear_ratios(g);
                    for (k, x) in r.iter().enumerate().take(8) {
                        slots[k] = u16_(*x, RATIO);
                    }
                    fields::set_gear_ratios(g, slots);
                    notes.push(format!("ratios filled from the top speed setting {} km/h", ts[2]));
                }
                None => notes.push("ratios set from the top speed setting; not derivable: left 0".into()),
            }
        }
    }

    // drivetrain (engine drag and clutch inertia stay the donor's)
    let dt = &mut p.drivetrain;
    dt.layout = layout;
    if let Some(m) = s.drivetrain.awd_mode_raw {
        dt.awd_mode = m;
    }
    writes::center_split(dt, layout, s.drivetrain.center_split);
    let wi = |k: usize| -> Result<u8, String> {
        let raw = (need(s.drivetrain.wheel_inertia_kgm2[k], "drivetrain.wheel_inertia_kgm2")? / PCT).round();
        Ok((raw / WHEEL_INERTIA_DIV).round().clamp(0.0, 255.0) as u8)
    };
    dt.wheel_inertia_f = wi(0)?;
    dt.wheel_inertia_r = wi(1)?;
    let b8 = s
        .drivetrain
        .drive_inertia_kgm2
        .map(|x| x.map_or(0.0, |v| (v / PCT).round()));
    // the driven axles: the record's drive inertias when it has them, else the layout's
    let (f, r) = if b8 == [0.0, 0.0] {
        gt2::driven_axles(layout)
    } else {
        (b8[0] > 0.0, b8[1] > 0.0)
    };
    [dt.drive_inertia_f, dt.drive_inertia_r] = gt2::gt2_drive_inertia(f, r);

    // differentials (the record's when it has them)
    writes::lsd(&mut p.lsd, &s.diffs);

    // brakes: GT4's byte (road), GT2's rule by mass (race)
    let b = s.brakes.torque_nm[0].map_or(0, |t| u8_(t, BRAKE_STEP));
    let front = match (race, gt2::gt4_brake_front(b)) {
        (false, Some(f)) => f,
        _ => gt2::gt2_brake_front_by_mass(mass, race),
    };
    writes::brakes(&mut p.brake, front);

    // suspension
    let su = &mut p.suspension;
    // a record with no suspension values keeps the donor's row (noted)
    let ride = [
        s.body.ride_height_m[0].unwrap_or(f64::from(su.ride_f) * MM),
        s.body.ride_height_m[1].unwrap_or(f64::from(su.ride_r) * MM),
    ];
    let ax = &s.axles;
    let spring_donor = (su.spring_f, su.spring_r);
    let spring = |k: usize| -> Result<u8, String> {
        // GT4 stores the rate (raw x 980 N/m); GT2's map position is the raw byte.
        // The rate first: a filled GT2 map position is the donor's
        match (ax[k].spring_npm, ax[k].spring_index) {
            (Some(n), _) => Ok(u8_(n, 980.0)),
            (None, Some(i)) => Ok(i),
            _ => Ok(if k == 0 { spring_donor.0 } else { spring_donor.1 }),
        }
    };
    let springs = [spring(0)?, spring(1)?];
    for k in 0..2 {
        // the camber byte is the record's angle as it is: no sign change
        if let Some(c) = ax[k].camber_rad.map(|c| u8_(c, DEG_10)) {
            writes::camber(su, k, c, Hold::Pin);
        }
        writes::ride(su, k, u8_(ride[k], MM), Hold::Pin);
        writes::spring(su, k, springs[k], Hold::Pin);
    }
    (su.damper_speed_f, su.damper_speed_r) = (100, 100);
    (su.bump_rubber_f, su.bump_rubber_r) = gt2::gt2_bump_rubber(layout);
    let tf = gt2::gt2_travel_mm(ride[0] / MM, race);
    let tr = gt2::gt2_travel_mm(ride[1] / MM, race);
    (su.bump_f, su.droop_f, su.bump_r, su.droop_r) = (tf.0, tf.1, tr.0, tr.1);
    writes::axle_dampers(su, ax, notes);
    let stab = if race {
        gt2::GT2_RACE_STAB_OPTION
    } else {
        let (f, r) = match (ax[0].stabilizer_step, ax[1].stabilizer_step) {
            (Some(f), Some(r)) => gt2::stab_by_table(&gt2::GT4_STAB_TABLE, (f, r)),
            _ => (50, 35),
        };
        [StabilizerRow::fixed(f), StabilizerRow::fixed(r)]
    };
    fields::set_stabilizers(su, stab);

    // tires: the car's own sizes, the kind's compounds and surface; steering and aids: the kind's records
    let k = base.kind(race);
    for a in 0..2 {
        let t = &s.tires[a].size;
        p.tire_size[a] = gt2::tire_size(
            need(t.width_m, "tires.size.width_m")?,
            need(t.aspect, "tires.size.aspect")?,
            need(t.rim_m, "tires.size.rim_m")?,
        )?;
        let row = usize::from(k.compound_rows[a]);
        p.compound[a] = base
            .rows
            .tire_compound
            .get(row)
            .cloned()
            .ok_or_else(|| format!("no compound row {row}"))?;
    }
    p.tires_front.compound = k.compound_rows[0];
    p.tires_rear.compound = k.compound_rows[1];
    p.tires_front.force_vol = k.surface_row;
    p.surface = base
        .rows
        .tire_force_vol
        .get(usize::from(k.surface_row))
        .cloned()
        .ok_or("no surface row")?;
    p.steer = k.steer;
    p.asc = k.asc;
    p.tcs = k.tcs;
    Ok(set)
}
