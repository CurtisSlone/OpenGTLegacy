//! GT3 cars on GT2's rows: the donor GT2 car's stock rows, rewritten from the record's values by GT3's rules.
//!
//! The record holds GT3's values in real units. It has the downforce, the track, the turbo, the fuel cut and
//! shift rpm, the stabilizers, the AWD type and the race body (`Car.facts`); it has no engine clutch rpm, shaft
//! inertias, suspension ranges, toe or tire size. Where the record keeps a value in another form, the rule
//! below gives GT3's integer back (doc comment at each); where it keeps none, the donor's row value stays and a
//! note says so.
//!
//! Three values are read as the record decodes them: the downforce (front and rear), the track (the tread
//! less twice the hub inset) and the center split (the default).

use ovol::models::records::car::{Car, CarKind, Wheel};
use ovol::models::records::gt2_rows as r;
use ovol::models::records::mesh::Positions;

use crate::base::Gt2Base;
use crate::fields::{self, StabilizerRow};
use crate::gt2::{self, DEG_10, MM, PCT, RATIO, need, u8_, u16_};
use crate::rows::{CarRowSet, RaceStart};
use crate::spec::VehicleSpec;
use crate::writes::{self, Hold, TurboRule};

/// The default donor (the Honda NSX).
pub const DONOR: &str = "hnann";
/// GT3's race mass constant: added at race start.
pub const RACE_MASS_ADD_KG: i32 = 120;
/// GT2's (and GT3's) damper low speed byte: the record's low speeds are this over the motion ratio.
const DAMPER_LOW_SPEED: f64 = 30.0;

/// Whether the car races as a race car: its stock racing modification's race body (`Car.facts.race_body`).
/// A record without it: GT3's category, race and rally cars as race bodies.
fn is_race(car: &Car) -> bool {
    match car.facts.as_ref().and_then(|f| f.race_body) {
        Some(r) => r,
        None => matches!(car.description.kind, Some(CarKind::Race | CarKind::Rally)),
    }
}

/// The donor: the GT2 twin when its stock chassis, engine, gearbox, drivetrain, racing modify and tire records
/// are its own ([`own_records`]), else [`DONOR`].
pub fn donor(base: &Gt2Base, car: &Car, notes: &mut Vec<String>) -> String {
    if let Some(t) = base.twin_of(&car.spec) {
        match own_records(base, t) {
            Ok(()) => {
                notes.push(format!("donor {t}: same wheelbase, length and catalog PS (twin)"));
                return t.to_string();
            }
            Err(e) => notes.push(format!("twin {t} not taken: {e}")),
        }
    }
    notes.push(format!("donor {DONOR}: the default donor"));
    DONOR.to_string()
}

/// Whether the records [`rows`] rewrites whole are the donor's own (another car owns none of them).
fn own_records(base: &Gt2Base, code: &str) -> Result<(), String> {
    let c = base.car(code)?;
    let db = &base.rows;
    let owner = |o: Option<u32>, what: &str| -> Result<(), String> {
        match o {
            Some(o) if o == c.id => Ok(()),
            _ => Err(format!("the donor's stock {what} record belongs to another car")),
        }
    };
    let at = |i: u16| usize::from(i);
    owner(db.chassis.get(at(c.part_chassis)).map(|x| x.owner), "chassis")?;
    owner(db.engine.get(at(c.part_engine)).map(|x| x.owner), "engine")?;
    owner(db.gear.get(at(c.part_gear)).map(|x| x.owner), "gearbox")?;
    owner(db.drivetrain.get(at(c.part_drivetrain)).map(|x| x.owner), "drivetrain")?;
    owner(
        db.racing_modify.get(at(c.part_racing_modify)).map(|x| x.owner),
        "racing modification",
    )?;
    owner(
        db.tires_front.get(at(c.part_tires_front)).map(|x| x.owner),
        "front tire",
    )?;
    owner(db.tires_rear.get(at(c.part_tires_rear)).map(|x| x.owner), "rear tire")
}

/// GT3's tire size on one axle as GT2's row holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TireCode {
    pub rim_in: u8,
    pub width_mm: u32,
    pub aspect_pct: u32,
}

impl TireCode {
    /// GT2's tire size row.
    pub fn row(&self) -> r::DbTireSize {
        r::DbTireSize {
            rim: self.rim_in,
            width: ((self.width_mm / 5) >> 1).min(255) as u8,
            profile: (self.aspect_pct / 5).min(255) as u8,
            unread_03: 0,
        }
    }
}

fn points(p: &Positions) -> Vec<[f32; 3]> {
    match p {
        Positions::F32(v) => v.clone(),
        Positions::Q16 { offset, scale, data } => data
            .iter()
            .map(|q| std::array::from_fn(|k| offset[k] + scale[k] * f32::from(q[k])))
            .collect(),
    }
}

/// The tire size of one drawn wheel. The record keeps no tire size; the install draws the tire from it (the
/// axle along x, the tread at radius `R`, the inner face at `-w / 2`, the outer sidewall 4 mm past `w / 2`,
/// the rim scale `b = R - 0.75 (R - rim radius)`): the width, the rim and the aspect come back from the tire
/// mesh's extent, snapped to GT3's steps (5 mm, whole inches, 5 %).
fn drawn_tire(car: &Car, w: &Wheel) -> Option<TireCode> {
    let v = &car.visual;
    let part = w
        .parts
        .iter()
        .filter_map(|&i| v.body.parts.get(i as usize))
        .find(|p| p.name == "tire")?;
    let q = points(&v.body.meshes.get(part.mesh as usize)?.positions);
    let (mut xl, mut xh, mut rl, mut rh) = (f64::MAX, f64::MIN, f64::MAX, 0f64);
    for p in &q {
        let rr = f64::from(p[1]).hypot(f64::from(p[2]));
        xl = xl.min(f64::from(p[0]));
        xh = xh.max(f64::from(p[0]));
        if rr > 1e-3 {
            rl = rl.min(rr);
        }
        rh = rh.max(rr);
    }
    let radius = w.radius_m.map_or(rh, f64::from);
    if xl >= xh || rl >= radius {
        return None;
    }
    let width_mm = (((xh - xl - 0.004) * 1000.0 / 5.0).round() * 5.0) as u32;
    let rim_r = (rl - 0.25 * radius) / 0.75;
    let rim_in = (rim_r * 2.0 / gt2::INCH).round();
    if width_mm == 0 || rim_in <= 0.0 {
        return None;
    }
    let aspect = (radius - rim_in * gt2::INCH / 2.0) / (f64::from(width_mm) / 1000.0);
    Some(TireCode {
        rim_in: rim_in.min(255.0) as u8,
        width_mm,
        aspect_pct: ((aspect * 100.0 / 5.0).round().max(0.0) * 5.0) as u32,
    })
}

/// The drawn wheels' tire sizes, front and rear (None: a wheel is not drawn).
pub fn drawn_tires(car: &Car) -> Option<[TireCode; 2]> {
    let w = &car.visual.wheels;
    let at = |place: u8| w.iter().find(|x| x.place == place);
    Some([drawn_tire(car, at(0).or(at(1))?)?, drawn_tire(car, at(2).or(at(3))?)?])
}

/// The drawn track (mm), front and rear: twice the wheel centers' x. The install places each wheel at the
/// tread / 2 less the hub inset, which is the record's track; this stands in for a record without a track.
pub fn drawn_track(car: &Car) -> Option<[u16; 2]> {
    let w = &car.visual.wheels;
    let axle = |a: [u8; 2]| -> Option<u16> {
        let xs: Vec<f64> = w
            .iter()
            .filter(|x| a.contains(&x.place))
            .map(|x| f64::from(x.centre[0].abs()))
            .collect();
        (!xs.is_empty()).then(|| (xs.iter().sum::<f64>() / xs.len() as f64 * 2000.0).round() as u16)
    };
    Some([axle([0, 1])?, axle([2, 3])?])
}

/// The spec's track and tire sizes from the record's drawing (the record keeps neither as a value; see
/// [`drawn_track`], [`drawn_tires`]); the tire sizes as GT2's row gives them back (width `10 code + 5` mm),
/// which the model fit uses. Call it before the rows and the model box.
pub fn drawn(car: &Car, v: &mut VehicleSpec, notes: &mut Vec<String>) {
    let own_track = car.spec.body.track_m.iter().all(Option::is_some);
    let b = &mut v.spec.body;
    match drawn_track(car).filter(|_| !own_track) {
        Some(t) => {
            b.track_m = [Some(f64::from(t[0]) * MM), Some(f64::from(t[1]) * MM)];
            v.filled.retain(|p| !p.starts_with("body.track_m"));
            notes.push(format!(
                "track {t:?} mm: the drawn wheel centers (GT3's tread less its hub inset; the record has no tread)"
            ));
        }
        None if own_track => {}
        None => notes.push("track: no drawn wheels; the donor's".into()),
    }
    match drawn_tires(car) {
        Some(t) => {
            for (k, c) in t.iter().enumerate() {
                let row = c.row();
                let s = &mut v.spec.tires[k].size;
                s.width_m = Some(f64::from(u32::from(row.width) * 10 + 5) * MM);
                s.aspect = Some(f64::from(row.profile) * gt2::PROFILE);
                s.rim_m = Some(f64::from(row.rim) * gt2::INCH);
            }
            v.filled.retain(|p| !p.starts_with("tires."));
            notes.push(format!(
                "tire sizes {t:?}: from the drawn tires (the record has no tire size)"
            ));
        }
        None => notes.push("tire sizes: no drawn tires; the donor's".into()),
    }
}

/// The engine row: GT3's curve (the slots past the curve 255 x 100 rpm and 0xFFFF; a negative torque
/// 0xFFFF), the power multiplier, the idle, the fuel cut (GT2's rev limit) and the shift rpm (GT2's redline).
/// GT3's clutch rpm is not in the record: the donor's.
fn engine(e: &mut r::DbEngine, v: &VehicleSpec, notes: &mut Vec<String>) -> Result<(), String> {
    let en = &v.spec.engine;
    let curve = en.torque_curve.as_ref().ok_or("engine.torque_curve: no value")?;
    let points: Vec<(u8, u16)> = curve
        .iter()
        .take(16)
        .map(|p| {
            let (rpm, torque) = gt2::curve_point(p);
            (rpm, if p[1] < 0.0 { 0xFFFF } else { torque })
        })
        .collect();
    writes::curve(e, &points, Some((255, 0xFFFF)));
    if let Some(p) = en.power_multiplier {
        e.power_mult = u8_(p, PCT);
    }
    e.idle = u8_(need(en.idle_rpm, "engine.idle_rpm")?, gt2::RPM_10);
    match (
        en.rev_limit_rpm.filter(|_| v.from_record("engine.rev_limit_rpm")),
        en.shift_rpm.filter(|_| v.from_record("engine.shift_rpm")),
    ) {
        (Some(cut), Some(shift)) => {
            e.rev_limit = u8_(cut, gt2::RPM_100);
            e.redline = u8_(shift, gt2::RPM_100);
        }
        _ => notes.push("engine: GT3's fuel cut and shift rpm are not in the record; the donor's".into()),
    }
    Ok(())
}

/// The gear row: GT3's count, reverse and forward ratios (a negative ratio 0xFFFF) and the final drive. An
/// adjustable box keeps its 0xFFFF ratios and gets GT3's top speed setting as GT2's auto level, min and max.
/// The record drops the negative ratios: a box with none has no gear count in the record (the donor's, noted).
/// Ratios filled from the donor are not written.
fn gears(g: &mut r::DbGear, v: &VehicleSpec, notes: &mut Vec<String>) -> Result<(), String> {
    let gb = &v.spec.gearbox;
    let own_ratios = !v.filled.iter().any(|p| p.starts_with("gearbox.ratios"));
    let fwd: Vec<f64> = if own_ratios {
        gb.ratios.clone().unwrap_or_default()
    } else {
        Vec::new()
    };
    let ratio = |x: f64| if x < 0.0 { 0xFFFF } else { u16_(x, RATIO) };
    let forward: Vec<u16> = fwd.iter().take(7).map(|x| ratio(*x)).collect();
    writes::ratios(g, ratio(need(gb.reverse, "gearbox.reverse")?), &forward);
    if fwd.is_empty() {
        notes.push(format!(
            "gear count {}: the record has no ratios (GT3's adjustable box); the donor's count",
            g.n_gears
        ));
    } else {
        g.n_gears = fwd.len().min(7) as u8;
    }
    writes::final_drive(g, u16_(need(gb.final_drive, "gearbox.final_drive")?, RATIO));
    g.adjustable = 0;
    if gb.adjustable == Some(true) {
        let ts = gb.top_speed_kmh.unwrap_or([0.0; 3]);
        g.adjustable = 1;
        (g.auto_level, g.auto_min, g.auto_max) = (u8_(ts[2], 10.0), u8_(ts[0], 10.0), u8_(ts[1], 10.0));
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
    let race = is_race(car);
    let donor_row = base.car(donor)?;
    let donor_id = donor_row.id;
    // the car row's race flag stays the donor's
    let mut set = CarRowSet::of_donor(&base.rows, donor_row, own, None)?;
    let p = &mut set.parts;
    let layout = gt2::layout_byte(need(s.drivetrain.layout, "drivetrain.layout")?);
    let mass = need(s.body.mass_kg, "body.mass_kg")?;

    // chassis (the grip stays the donor's)
    writes::chassis(&mut p.chassis, s, mass, None)?;

    engine(&mut p.engine, v, notes)?;
    gears(&mut p.gear, v, notes)?;

    // drivetrain (engine drag and clutch inertia stay the donor's)
    let dt = &mut p.drivetrain;
    if dt.layout != layout {
        notes.push(format!(
            "drivetrain: GT3 layout {layout} on a donor of layout {} (inertias stay the donor's)",
            dt.layout
        ));
    }
    dt.layout = layout;
    // GT3's AWD type (254 none, which the record keeps as None)
    dt.awd_mode = s
        .drivetrain
        .awd_mode_raw
        .filter(|_| v.from_record("drivetrain.awd_mode_raw"))
        .unwrap_or(254);
    // the record's center split is GT3's default
    writes::center_split(dt, layout, s.drivetrain.center_split);
    // GT3's shaft inertias are not in the record: the layout's driven axles
    let (f, r) = gt2::driven_axles(layout);
    [dt.drive_inertia_f, dt.drive_inertia_r] = gt2::gt2_drive_inertia(f, r);
    // GT3's wheel inertia (stored x 0.01 kg m^2): `(raw + 12) / 25`
    let wi = |k: usize| -> Result<u8, String> {
        let raw = (need(s.drivetrain.wheel_inertia_kgm2[k], "drivetrain.wheel_inertia_kgm2")? / PCT).round();
        Ok(((raw as u32 + 12) / 25).min(255) as u8)
    };
    (dt.wheel_inertia_f, dt.wheel_inertia_r) = (wi(0)?, wi(1)?);

    // brakes: GT2's mass rule of the kind, on the donor's own record (a shared one stays the donor's)
    if p.brake.owner == donor_id {
        writes::brakes(&mut p.brake, gt2::gt2_brake_front_by_mass(mass, race));
    } else {
        notes.push("brakes: the donor's stock brake record is shared: kept".into());
    }

    // suspension, on the donor's own record
    if p.suspension.owner == donor_id {
        let su = &mut p.suspension;
        let own_stab = (0..2).all(|k| v.from_record(&format!("axles.{k}.stabilizer_step")));
        match (race, s.axles[0].stabilizer_step, s.axles[1].stabilizer_step) {
            (true, ..) => fields::set_stabilizers(su, gt2::GT2_RACE_STAB_OPTION),
            (false, Some(f), Some(r)) if own_stab => {
                // GT3's stock stabilizer values through the class table
                let (f, r) = gt2::stab_by_table(&gt2::GT3_STAB_TABLE, (f, r));
                fields::set_stabilizers(su, [StabilizerRow::fixed(f), StabilizerRow::fixed(r)]);
            }
            _ => notes.push("stabilizers: GT3's stock stabilizers are not in the record; the donor's".into()),
        }
        let ride = [
            s.body.ride_height_m[0].unwrap_or(f64::from(su.ride_f) * MM),
            s.body.ride_height_m[1].unwrap_or(f64::from(su.ride_r) * MM),
        ];
        // travel: GT2's rule on GT3's front ride height, both axles
        let (b, d) = gt2::gt2_travel_mm((ride[0] / MM).round(), race);
        (su.bump_f, su.bump_r, su.droop_f, su.droop_r) = (b, b, d, d);
        (su.bump_rubber_f, su.bump_rubber_r) = gt2::gt2_bump_rubber(layout);
        let ax = &s.axles;
        // the motion ratio (GT2's damper scale): the record's low damper speeds are GT3's 30 over it
        let motion = |k: usize| -> Option<u8> {
            let lo = ax[k].bound.as_ref()?.low_speed_mps;
            (lo > 0.0).then(|| (DAMPER_LOW_SPEED / lo).round().clamp(0.0, 255.0) as u8)
        };
        let m = [motion(0), motion(1)];
        if let [Some(f), Some(r)] = m {
            (su.damper_speed_f, su.damper_speed_r) = (f, r);
        }
        let scale = [su.damper_speed_f, su.damper_speed_r];
        // springs: the record's rate is `raw x 980 x motion / 100` N/m
        let spring = |k: usize| -> Option<u8> {
            let n = ax[k].spring_npm?;
            (scale[k] > 0).then(|| u8_(n / 980.0 * 100.0 / f64::from(scale[k]), 1.0))
        };
        if let (Some(f), Some(r)) = (spring(0), spring(1)) {
            writes::spring(su, 0, f, Hold::Pin);
            writes::spring(su, 1, r, Hold::Pin);
        }
        let rh = |x: f64| ((x / MM).round() as u32).min(255) as u8;
        for k in 0..2 {
            // camber: the record's is `raw x -0.1` degrees
            if let Some(c) = ax[k].camber_rad.map(|c| u8_(-c, DEG_10)) {
                writes::camber(su, k, c, Hold::Pin);
            }
            writes::ride(su, k, rh(ride[k]), Hold::Pin);
        }
        writes::axle_dampers(su, ax, notes);
    } else {
        notes.push("suspension: the donor's stock suspension record is shared: kept".into());
    }

    // LSD (GT3's own on the donor's own record)
    if p.lsd.owner == donor_id {
        writes::lsd(&mut p.lsd, &s.diffs);
    } else {
        notes.push("lsd: the donor's stock LSD record is shared: kept".into());
    }
    // the stock turbo row into the stock turbo kit row
    match s.engine.turbo.as_ref().filter(|_| v.from_record("engine.turbo")) {
        Some(t) => writes::turbo(&mut p.turbo, t, TurboRule::Gated { stage2_whole: false }),
        None => notes.push("turbo: GT3's turbo row is not in the record; the donor's".into()),
    }

    // racing modify: track, width, Cd (a Cd of 0 keeps the donor's), downforce (the record's front and rear)
    let rm = &mut p.racing_modify;
    match (s.aero.cl, v.from_record("aero.cl.0") && v.from_record("aero.cl.1")) {
        ([Some(f), Some(r)], true) => {
            writes::downforce(rm, 0, u8_(f, PCT), Hold::Pin);
            writes::downforce(rm, 1, u8_(r, PCT), Hold::Pin);
        }
        _ => notes.push("downforce: not in the record; the donor's".into()),
    }
    let track = [
        need(s.body.track_m[0], "body.track_m.0")?,
        need(s.body.track_m[1], "body.track_m.1")?,
    ];
    writes::track_width(rm, track, need(s.body.width_m, "body.width_m")?);
    if let Some(cd) = s.aero.cd.map(|x| u8_(x, PCT)).filter(|x| *x > 0) {
        rm.cd = cd;
    }

    // tires: GT3's sizes on the donor's tire records (compounds and surface the donor's)
    match drawn_tires(car) {
        Some(t) => p.tire_size = [t[0].row(), t[1].row()],
        None => notes.push("tire sizes: the donor's".into()),
    }

    // race start: GT3's added mass and its own unsprung mass bytes (stored x 0.25 kg)
    let un = |k: usize| {
        s.axles[k]
            .unsprung_kg
            .map_or(0, |x| (x * 4.0).round().clamp(0.0, 255.0) as u8)
    };
    let u = [un(0), un(1)];
    set.race_start = Some(RaceStart {
        mass_add_kg: RACE_MASS_ADD_KG,
        unsprung_x4: (u[0] > 0 && u[1] > 0).then_some(u),
    });
    Ok(set)
}
