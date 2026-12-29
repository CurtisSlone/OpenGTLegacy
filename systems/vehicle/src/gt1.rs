//! GT1 cars on GT2's rows: the donor GT2 car's stock rows with GT1's own SPEC values written over them. GT1's
//! SPEC record is GT2's race spec before GT2 split it into parts, in GT2's units, so each value below is GT1's
//! byte recovered from the record's real units. What GT1 stores in another scale (brakes, dampers, stabilizers,
//! LSD, chassis grip, compounds, wheel inertias) stays the donor's.
//!
//! What the record gives:
//! * Its spec is SPEC with the stock EQUIP parts applied: a car with a stock racing part has the part's track,
//!   width, Cd and rim. The part's values replace SPEC's (they are not a delta), so SPEC's own cannot be
//!   derived from the record: those cars keep the record's values.
//! * The GT1 car code is the record's `Car.facts.code`. A record without it: the donor is the GT2 car that
//!   agrees with the record on the most GT1 SPEC values ([`donor`]).
//! * The downforce and the turbo block are the record's; a record without them keeps the donor's (noted).
//! * A record with no SPEC values is not presented. Arcade bodies are not presented (an arcade body copies
//!   one).

use engine_core::units::W_PER_DISC_PS;
use ovol::models::records::car::{Car, CarKind};

use crate::base::{Gt2Base, code_text, is_race};
use crate::fields;
use crate::gt2::{self, DEG_10, MM, PCT, RATIO, RPM_10, RPM_100, need, u8_, u16_};
use crate::rows::{CarRowSet, PartRows};
use crate::spec::VehicleSpec;
use crate::writes::{self, Hold, TurboRule};

/// GT1's catalog torque unit (kgf.m x 100), in N.m.
pub const KGFM_X100_NM: f64 = 0.098_066_5;
/// The GT2 curve's unused slot: 255 x 100 rpm, torque 0xFFFF.
pub const CURVE_FILLER: (u8, u16) = (255, 0xFFFF);
/// The fewest of GT1's SPEC values a GT2 car of the same maker and kind must hold to stand for GT2's car of the same
/// code (of the 22 values [`agreement`] compares).
pub const SAME_CAR_MIN: usize = 10;
/// [`SAME_CAR_MIN`] for a race car (GT2 rebuilt its race cars' parts: fewer of GT1's values stay).
pub const SAME_RACE_MIN: usize = 6;

/// Whether a car ID is a GT1 arcade body (`gt1-arcade-<k>`). An arcade body copies another body (its
/// `variant_of`) and is not presented: it is offered through the body it copies, so lists that start a drive
/// leave it out.
pub fn is_arcade_body(id: &str) -> bool {
    id.starts_with("gt1-arcade-")
}

/// GT1's maker by content maker ID, as the code's first letter (GT2 kept the letters).
fn maker_letter(maker: &str) -> Option<u8> {
    Some(match maker {
        "mazda" => b'a',
        "chevrolet" => b'c',
        "dodge" => b'd',
        "honda" => b'h',
        "aston-martin" => b'l',
        "mitsubishi" => b'm',
        "nissan" => b'n',
        "subaru" => b's',
        "toyota" => b't',
        "tvr" => b'v',
        _ => return None,
    })
}

/// GT1's SPEC values as GT2's integers, recovered from the record (None: the record lacks it).
#[derive(Clone, Debug, Default)]
pub struct Gt1Values {
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub length: Option<u16>,
    pub wheelbase: Option<u16>,
    pub front_weight: Option<u8>,
    pub track: [Option<u16>; 2],
    pub mass: Option<u16>,
    pub ride: [Option<u8>; 2],
    pub cd: Option<u8>,
    pub idle: Option<u8>,
    pub redline: Option<u8>,
    pub rev_limit: Option<u8>,
    /// The curve's points (x 100 rpm, kgf.m x 100), at most 16.
    pub curve: Vec<(u8, u16)>,
    /// The power multiplier, %.
    pub power_pct: Option<u8>,
    pub ps: Option<u16>,
    /// Its engine speed, x 10 rpm (GT2's engine row form).
    pub ps_rpm: Option<u16>,
    pub displacement: Option<u16>,
    /// The catalog torque in GT2's 0.1 kgf.m (GT1's 1/100 rounded: `(v + 5) / 10`).
    pub torque_shown: Option<u16>,
    pub reverse: Option<u16>,
    /// The forward ratios (x 1000), as many as the box has gears.
    pub ratios: Vec<u16>,
    pub final_drive: Option<u16>,
    pub clutch_release: Option<u8>,
    pub layout: Option<u8>,
    pub awd_mode: Option<u8>,
    pub spring: [Option<u8>; 2],
    /// The front camber, 0.1 degree.
    pub camber_front: Option<u8>,
    /// Tire size codes front, rear: (rim inches, width code, profile code).
    pub tire: [Option<(u8, u8, u8)>; 2],
    pub steer: Option<(u8, u8)>,
    pub race: bool,
}

fn mm16(x: Option<f64>) -> Option<u16> {
    x.map(|v| u16_(v, MM))
}

/// The record's GT1 values, each as SPEC's byte.
pub fn values(car: &Car) -> Gt1Values {
    let s = &car.spec;
    let mut v = Gt1Values {
        width: mm16(s.body.width_m),
        height: mm16(s.body.height_m),
        length: mm16(s.body.length_m),
        wheelbase: mm16(s.body.wheelbase_m),
        front_weight: s.body.front_weight.map(|x| u8_(x, PCT)),
        track: s.body.track_m.map(mm16),
        mass: s.body.mass_kg.map(|m| m.round().clamp(0.0, 65535.0) as u16),
        ride: s.body.ride_height_m.map(|x| x.map(|v| u8_(v, MM))),
        cd: s.aero.cd.map(|x| u8_(x, PCT)),
        idle: s.engine.idle_rpm.map(|x| u8_(x, RPM_10)),
        redline: s.engine.redline_rpm.map(|x| u8_(x, RPM_100)),
        rev_limit: s.engine.rev_limit_rpm.map(|x| u8_(x, RPM_100)),
        curve: s
            .engine
            .torque_curve
            .iter()
            .flatten()
            .take(16)
            .map(gt2::curve_point)
            .collect(),
        // at least 1
        power_pct: s.engine.power_multiplier.map(|x| u8_(x, PCT).max(1)),
        ps: s.engine.rated.power_w.map(|w| u16_(w, W_PER_DISC_PS)),
        ps_rpm: s.engine.rated.power_rpm.map(|x| u16_(x, 10.0)),
        displacement: s.engine.rated.displacement_cc.map(|c| u16_(c, 1.0)),
        torque_shown: s
            .engine
            .rated
            .torque_nm
            .map(|t| ((t / KGFM_X100_NM).round() as u32 + 5).div_euclid(10).min(65535) as u16),
        reverse: s.gearbox.reverse.filter(|x| *x > 0.0).map(|x| u16_(x, RATIO)),
        ratios: s
            .gearbox
            .ratios
            .iter()
            .flatten()
            .take(7)
            .map(|x| u16_(*x, RATIO))
            .collect(),
        final_drive: s.gearbox.final_drive.filter(|x| *x > 0.0).map(|x| u16_(x, RATIO)),
        clutch_release: s.gearbox.clutch.release_rpm.map(|x| u8_(x, RPM_10)),
        layout: s.drivetrain.layout.map(gt2::layout_byte),
        awd_mode: s.drivetrain.awd_mode_raw,
        // the record holds the rate (byte x 980 N/m); GT2's spring byte is GT1's
        spring: [0, 1].map(|k| s.axles[k].spring_npm.map(|n| u8_(n, 980.0))),
        // the record holds -byte x 0.1 degree
        camber_front: s.axles[0].camber_rad.map(|c| u8_(-c, DEG_10)),
        tire: [0, 1].map(|k| {
            let t = &s.tires[k].size;
            let (w, a, rim) = (t.width_m?, t.aspect?, t.rim_m?);
            gt2::tire_size(w, a, rim).ok().map(|z| (z.rim, z.width, z.profile))
        }),
        steer: match (s.steering.max_angle_rad, s.steering.angle_b_rad) {
            (Some(a), Some(b)) => Some((u8_(a.to_degrees(), 1.0), u8_(b.to_degrees(), 1.0))),
            _ => None,
        },
        race: car.description.kind == Some(CarKind::Race),
    };
    if v.ratios.is_empty() {
        v.reverse = None;
    }
    v
}

/// How many of the record's GT1 values a GT2 car's stock rows hold.
pub fn agreement(v: &Gt1Values, s: &PartRows) -> usize {
    let mut n = 0;
    let mut eq = |a: Option<u32>, b: u32| n += usize::from(a == Some(b));
    let c = &s.chassis;
    eq(v.wheelbase.map(u32::from), u32::from(c.wheelbase));
    eq(v.length.map(u32::from), u32::from(c.length));
    eq(v.height.map(u32::from), u32::from(c.height));
    eq(v.mass.map(u32::from), u32::from(c.mass));
    eq(v.front_weight.map(u32::from), u32::from(c.front_weight));
    let e = &s.engine;
    eq(v.ps.map(u32::from), u32::from(e.power_ps));
    eq(v.displacement.map(u32::from), u32::from(e.displacement));
    eq(v.torque_shown.map(u32::from), u32::from(e.torque_shown));
    eq(v.idle.map(u32::from), u32::from(e.idle));
    eq(v.redline.map(u32::from), u32::from(e.redline));
    eq(v.rev_limit.map(u32::from), u32::from(e.rev_limit));
    eq(v.layout.map(u32::from), u32::from(s.drivetrain.layout));
    let g = &s.gear;
    eq(v.final_drive.map(u32::from), u32::from(g.final_default));
    let fwd = &fields::gear_ratios(g)[1..];
    eq(
        (!v.ratios.is_empty()).then_some(1),
        u32::from(fwd.iter().take(v.ratios.len()).eq(v.ratios.iter()) && usize::from(g.n_gears) == v.ratios.len()),
    );
    let su = &s.suspension;
    eq(v.spring[0].map(u32::from), u32::from(su.spring_f));
    eq(v.spring[1].map(u32::from), u32::from(su.spring_r));
    eq(v.camber_front.map(u32::from), u32::from(su.camber_f));
    eq(v.ride[0].map(u32::from), u32::from(su.ride_f));
    eq(v.ride[1].map(u32::from), u32::from(su.ride_r));
    for k in 0..2 {
        let z = &s.tire_size[k];
        eq(v.tire[k].map(|t| u32::from(t == (z.rim, z.width, z.profile))), 1);
    }
    eq(v.steer.map(|t| u32::from(t == (s.steer.max_angle, s.steer.angle_b))), 1);
    n
}

/// Whether a GT2 code is one of GT2's own new codes (a `2` second: `a2gln`). GT2 kept GT1's codes for the cars it
/// carried over, and no GT1 code has a `2` second, so such a car is never GT1's code.
fn gt2_new_code(code: &str) -> bool {
    code.as_bytes().get(1) == Some(&b'2')
}

/// The donor:
/// 1. GT2's car of the record's code (`Car.facts.code`). A record without a code: a GT2 car of the same maker
///    (the code's first letter) and kind, not a GT2 new code, holding at least
///    [`SAME_CAR_MIN`] (road) or [`SAME_RACE_MIN`] (race) of GT1's values; the one holding the most, then the
///    nearest mass, then GT2's row order;
/// 2. the twin: the same wheelbase, length, catalog PS and layout, the nearest mass, then GT2's row order;
/// 3. the loose twin: the same wheelbase, layout and kind, length within 10 mm, catalog PS within 3 %, the
///    nearest PS, then mass, then code;
/// 4. GT2's road car of the same layout nearest in mass (the lower code on a tie).
pub fn donor(base: &Gt2Base, car: &Car, notes: &mut Vec<String>) -> String {
    let v = values(car);
    let own_code = car.facts.as_ref().and_then(|f| f.code.as_deref());
    if let Some(c) = own_code
        && base.car(c).is_ok()
        && v.mass.is_some()
    {
        notes.push(format!("donor {c}: GT2's same car (the same code)"));
        return c.to_string();
    }
    let (Some(wb), Some(len), Some(ps), Some(layout), Some(kg)) = (v.wheelbase, v.length, v.ps, v.layout, v.mass)
    else {
        notes.push("donor uv12n: the record has no SPEC values (no wheelbase, length, power, layout or mass)".into());
        return "uv12n".into();
    };
    let letter = car.description.maker.as_deref().and_then(maker_letter);
    let sets: Vec<(String, bool, PartRows)> = base
        .rows
        .cars
        .iter()
        .filter_map(|c| Some((code_text(c.id), is_race(c), CarRowSet::stock_of(&base.rows, c).ok()?.parts)))
        .collect();
    let min = if v.race { SAME_RACE_MIN } else { SAME_CAR_MIN };
    let same = sets
        .iter()
        .enumerate()
        .filter(|(_, (code, race, _))| {
            letter.is_some_and(|l| code.as_bytes().first() == Some(&l)) && *race == v.race && !gt2_new_code(code)
        })
        .map(|(i, (code, _, s))| (i, code, s, agreement(&v, s)))
        // with the record's code known, GT2 has no car of it: no same-car stand-in
        .filter(|x| x.3 >= min && own_code.is_none())
        .min_by_key(|(i, _, s, a)| (usize::MAX - a, s.chassis.mass.abs_diff(kg), *i));
    if let Some((_, code, _, a)) = same {
        notes.push(format!(
            "donor {code}: GT2's same car ({a} of GT1's values equal, same maker and kind; for GT2's car of the same \
             code, the record has no GT1 code)"
        ));
        return code.clone();
    }
    let twin = sets
        .iter()
        .enumerate()
        .filter(|(_, (_, _, s))| {
            s.chassis.wheelbase == wb
                && s.chassis.length == len
                && s.engine.power_ps == ps
                && s.drivetrain.layout == layout
        })
        .min_by_key(|(i, (_, _, s))| (s.chassis.mass.abs_diff(kg), *i));
    if let Some((_, (code, _, _))) = twin {
        notes.push(format!(
            "donor {code}: GT2's same car by wheelbase, length and catalog PS (twin)"
        ));
        return code.clone();
    }
    let loose = sets
        .iter()
        .filter(|(_, race, s)| {
            s.chassis.wheelbase == wb
                && s.chassis.length.abs_diff(len) <= 10
                && s.drivetrain.layout == layout
                && *race == v.race
                && (f64::from(s.engine.power_ps) - f64::from(ps)).abs() <= 0.03 * f64::from(ps)
        })
        .min_by_key(|(code, _, s)| {
            (
                s.engine.power_ps.abs_diff(ps),
                s.chassis.mass.abs_diff(kg),
                code.clone(),
            )
        });
    if let Some((code, _, _)) = loose {
        notes.push(format!(
            "donor {code}: GT2's same car by wheelbase and layout, length within 10 mm, catalog PS within 3 % (twin)"
        ));
        return code.clone();
    }
    let near = sets
        .iter()
        .filter(|(_, race, s)| !race && s.drivetrain.layout == layout && s.chassis.mass > 0)
        .min_by_key(|(code, _, s)| (s.chassis.mass.abs_diff(kg), code.clone()));
    match near {
        Some((code, _, _)) => {
            notes.push(format!(
                "donor {code}: GT2's road car of the same layout nearest in mass"
            ));
            code.clone()
        }
        None => {
            notes.push(format!("donor uv12n: no GT2 road car of layout {layout}"));
            "uv12n".into()
        }
    }
}

/// Whether the donor is the same car (GT2's car of the code or a twin), from the donor note.
fn shared(notes: &[String]) -> bool {
    notes.iter().any(|n| n.starts_with("donor ") && n.contains("same car"))
}

fn put<T: Copy>(slot: &mut T, v: Option<T>) {
    if let Some(v) = v {
        *slot = v;
    }
}

/// The donor's rows rewritten with GT1's values.
pub fn rows(
    base: &Gt2Base,
    car: &Car,
    v: &VehicleSpec,
    donor: &str,
    own: u32,
    notes: &mut Vec<String>,
) -> Result<CarRowSet, String> {
    if is_arcade_body(&car.id) {
        return Err(format!(
            "{}: an arcade body, offered through the body it copies ({:?})",
            car.id, car.description.variant_of
        ));
    }
    let g1 = values(car);
    let mass = need(g1.mass, "body.mass_kg")?;
    let layout = need(g1.layout, "drivetrain.layout")?;
    if g1.curve.is_empty() {
        return Err(format!("{}: GT1 curve of 0 points", car.id));
    }
    let race = v.kind == CarKind::Race;
    let mut set = CarRowSet::of_donor(&base.rows, base.car(donor)?, own, Some(race))?;
    let p = &mut set.parts;
    let is_shared = shared(notes);
    let mut gaps: Vec<&str> = Vec::new();

    // body: only the values the record has; the inertia rule only on a donor that is not the same car
    let c = &mut p.chassis;
    put(&mut c.front_weight, g1.front_weight);
    put(&mut c.length, g1.length);
    put(&mut c.height, g1.height);
    put(&mut c.wheelbase, g1.wheelbase);
    c.mass = mass;
    if !is_shared {
        // GT1 stores 48 / 30 steps on most cars: GT2's rule from the mass
        (c.yaw_inertia, c.pitch_inertia, c.roll_inertia) = gt2::inertia_rule(f64::from(mass));
    }
    let rm = &mut p.racing_modify;
    put(&mut rm.cd, g1.cd);
    put(&mut rm.track_f, g1.track[0]);
    put(&mut rm.track_r, g1.track[1]);
    put(&mut rm.width, g1.width);
    // the downforce (GT2's Cl x 100 byte), the whole range at it
    match car.spec.aero.cl {
        [Some(f), Some(r)] => {
            writes::downforce(rm, 0, u8_(f, PCT), Hold::Pin);
            writes::downforce(rm, 1, u8_(r, PCT), Hold::Pin);
        }
        _ => gaps.push("downforce (SPEC +0x88)"),
    }

    // engine: the curve with GT2's filler past its points, and the catalog figures
    let e = &mut p.engine;
    writes::curve(e, &g1.curve, Some(CURVE_FILLER));
    put(&mut e.idle, g1.idle);
    put(&mut e.redline, g1.redline);
    put(&mut e.rev_limit, g1.rev_limit);
    put(&mut e.power_mult, g1.power_pct);
    put(&mut e.displacement, g1.displacement);
    put(&mut e.power_ps, g1.ps);
    put(&mut e.power_rpm, g1.ps_rpm);
    put(&mut e.torque_shown, g1.torque_shown);
    put(&mut e.clutch_release, g1.clutch_release);

    // gearbox: GT1's box, fixed; the set-up's final range the donor's moved with the default
    let g = &mut p.gear;
    if !g1.ratios.is_empty() {
        writes::ratios(g, g1.reverse.unwrap_or(0xFFFF), &g1.ratios);
        g.n_gears = g1.ratios.len() as u8;
    }
    if let Some(f) = g1.final_drive {
        let d0 = f64::from(g.final_default);
        let scale = |x: u16| {
            if d0 > 0.0 {
                (f64::from(x) / d0 * f64::from(f)).round().clamp(0.0, 65535.0) as u16
            } else {
                x
            }
        };
        (g.final_min, g.final_max, g.final_default) = (scale(g.final_min), scale(g.final_max), f);
    }
    g.adjustable = 0;

    // drivetrain (GT1 writes 0 where GT2 writes 254: not 4WD)
    let dt = &mut p.drivetrain;
    if layout != dt.layout {
        let (f, r) = gt2::driven_axles(layout);
        [dt.drive_inertia_f, dt.drive_inertia_r] = gt2::gt2_drive_inertia(f, r);
        if layout != 2 {
            dt.center_split = 255;
        }
    }
    dt.layout = layout;
    if layout == 2 {
        match g1.awd_mode {
            Some(m) => dt.awd_mode = m,
            None => gaps.push("4WD mode (SPEC +0x51)"),
        }
    } else {
        dt.awd_mode = 254;
    }

    // suspension: springs, ride heights and camber (the front camber on both axles); the donor's ranges are
    // widened to hold them
    let su = &mut p.suspension;
    for k in 0..2 {
        if let Some(c) = g1.camber_front {
            writes::camber(su, k, c, Hold::Widen);
        }
        if let Some(x) = g1.ride[k] {
            writes::ride(su, k, x, Hold::Widen);
        }
        if let Some(x) = g1.spring[k] {
            writes::spring(su, k, x, Hold::Widen);
        }
    }

    // tires: GT2's size codes
    for k in 0..2 {
        if let Some((rim, width, profile)) = g1.tire[k] {
            let z = &mut p.tire_size[k];
            (z.rim, z.width, z.profile) = (rim, width, profile);
        }
    }
    if !is_shared {
        // GT1's own turbo block on a car with no GT2 car of its own
        match &car.spec.engine.turbo {
            Some(t) => writes::turbo(&mut p.turbo, t, TurboRule::AsStored),
            None => gaps.push("turbo block (SPEC +0x2D, +0x178)"),
        }
    }
    notes.extend(gaps.into_iter().map(|g| format!("{g}: not in the record, the donor's")));
    Ok(set)
}
