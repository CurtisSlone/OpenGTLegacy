//! The spec expansion, classic: [`RaceSpec`] -> [`CarSpec<Classic>`], GT2's race-init car build ovl0
//! `80031954` with its callees (engine block resident `80075238` + turbo `80074FD8`; drivetrain `80034770` with
//! the drive code `80075F80`, the wheel radii `80075EBC` and the gearbox refill `800346EC` -> `80074A48`; suspension
//! `80030F40` / `80030D4C` / `800312A8`; tire curves `80031488` / `800316A0` / `80031740`; the steering limit
//! `8003B544`; the top speed and brake terms `80030C08` / `800308FC`).
//!
//! Every integer step is GT2's (truncating C division, `Q12mul`,
//! the 64-bit shifted divide, the s16 stores); the step order is GT2's where a later step reads an earlier result.
//!
//! The inputs beyond the spec ([`SpecContext`]) come from the race init (the AI table's grip mix, the air
//! factor and rolling resistance of the seed rebuild, the event's AI grip bytes, the course's dirt flag) and from the
//! player's own files (the overlay's spring map, LSD letters and gearbox fill table; the executable's sine / atan
//! tables).

// Per-axle and per-point loops index several parallel tables at once, as GT2's code does.
#![allow(clippy::needless_range_loop)]

use classic_core::math::{div_shift, div32, isqrt, mulsh_floor64, q12_mul as q12, wsum};

use super::marks::{Branch, reach};
use cardb::part_scales::{ONE, scaled};
use cardb::{ByteCurve, Damper as SpecDamper, RaceSpec, SlipSide};
use crate::classic::ClassicTables;
use crate::components::spec::*;
use crate::ids::PerAxle;
use classic_core::units::{
    Ang4096, BoostQ12, Classic, Curve, EngineSpeedQ12, ForceQ4, MassQ4, PhysLen, Q12, Rpm, SpeedQ12, TorqueQ4,
};

/// Gravity, m/s^2 x 4096 (9.8 x 4096 = 40140.8).
pub const GRAVITY: i32 = 40141;

/// Who drives the car (GT2 control type car+0x489; only the AI's axle grips are scaled by the event).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecDriver {
    Ai,
    Other,
}

/// The rolling resistance the top speed estimate uses (VS-8's seed rebuild: tarmac's rolling resistance, Q12, and the
/// speed curve `801C8190`: speed (m/s Q12) -> factor (Q12)).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RollingResistance {
    pub tarmac: i32,
    pub speed_curve: Vec<(i32, i32)>,
}

/// Tables of the race overlay the expansion reads (game data, from the player's files).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayTables {
    /// The spring range (`80046CE8`, `80046CE9`: 16, 85 in 0.1 kgf/mm).
    pub spring_map: [u8; 2],
    /// The LSD kind letters (`80046CEC`: "frnmhvyt").
    pub lsd_letters: [i8; 8],
    /// The gearbox fill table (resident `800920DA`): 6 bytes per gear count 0..7 (rows 5..7 used).
    pub gear_fill: [[u8; 6]; 8],
}

/// Everything the expansion reads besides the spec.
#[derive(Clone, Copy, Debug)]
pub struct SpecContext<'a> {
    pub driver: SpecDriver,
    /// The event's AI grip bytes per drive class, [front, rear] % (0 = 100; `EventRules::ai_grip`).
    pub event_ai_grip: [[u8; 2]; 4],
    /// The AI table's grip mix per drive class (Q12; `AiClassRow::grip_mix`).
    pub ai_grip_mix: [i16; 4],
    /// The course is a dirt course (course info flag 4).
    pub dirt_course: bool,
    /// The air factor (Q12; 3276 = 0.8 from the seed rebuild).
    pub air_factor: i32,
    pub rolling: &'a RollingResistance,
    pub overlay: &'a OverlayTables,
    pub tables: &'a ClassicTables,
}

#[inline]
fn s16(v: i32) -> i32 {
    v as i16 as i32
}

/// C's `(v + (v < 0)) >> 1`: halve toward zero.
#[inline]
fn half(v: i32) -> i32 {
    (v + ((v as u32) >> 31) as i32) >> 1
}

/// `(v x 40141 x 4) >> 12` with GT2's rounding toward zero for negative (the kgf.m -> 1/4 N.m conversion, 39.2).
#[inline]
fn kgf_to_q4(v: i32) -> i32 {
    let t = v.wrapping_mul(160_564);
    (if t < 0 { t + 4095 } else { t }) >> 12
}

/// `((49 v << 12) + v) << s >> 12` with rounding toward zero: the 98 x 2^(s-1) N-per-unit conversions (brakes s = 3,
/// dampers s = 2, stabilizer s = 3).
#[inline]
fn n98(v: i32, s: u32) -> i32 {
    let t = ((v * 49) << 12).wrapping_add(v).wrapping_shl(s);
    (if t < 0 { t + 4095 } else { t }) >> 12
}

/// Resident `80075C3C` (the car database's; one implementation).
pub use cardb::engine::curve_lookup;

/// Ovl0 `8003D7F4`: the s16 curve lookup (clamped; the step in 32-bit C division).
pub fn curve_s16(x: &[i16], y: &[i16], v: i32) -> i32 {
    let v = s16(v);
    let last = x.len() - 1;
    if x[0] as i32 >= v {
        return y[0] as i32;
    }
    if v >= x[last] as i32 {
        return y[last] as i32;
    }
    let mut i = 1;
    while i < last {
        if v < x[i] as i32 {
            break;
        }
        i += 1;
    }
    let (x0, y0) = (x[i - 1] as i32, y[i - 1] as i32);
    y0 + div32((v - x0) * (y[i] as i32 - y0), x[i] as i32 - x0)
}

/// Ovl0 `80039EF8`: the lateral curve read at a signed slip angle (mirrored past 90 degrees, odd in the angle).
pub fn lateral_at(x: &[i16], y: &[i16], a: i32) -> i32 {
    let (v, sign) = if a < -1024 {
        (a + 2048, -1)
    } else if a < 0 {
        (-a, -1)
    } else if a < 1024 {
        (a, 1)
    } else {
        (2048 - a, 1)
    };
    sign * s16(curve_s16(x, y, v))
}

/// Ovl0 `80030B50`: masses under 900 kg are raised (750..900 -> 810..900, under 750 -> 810).
pub fn mass_floor(kg: i32) -> i32 {
    if kg >= 900 {
        return kg;
    }
    reach(Branch::MassFloor);
    let m = kg.max(750);
    if m < 401 { 600 } else { (m - 400) * 300 / 500 + 600 }
}

/// Resident `80075EBC` and `80074A48` (the car database's gearbox fill: the fit, the garage entry and race init use
/// one implementation).
pub use cardb::gearbox::{gear_fill, tire_radius};

/// GT2's in-place changes to the spec at race init: the layout clamp (`80031954`), the gearbox refill
/// (`800346EC`), the first curve points forced to zero (`80031488`, `800316A0`, `80031740`) and the engine's last
/// torque point (`80075238`). The expansion works on the spec as left by these.
pub fn race_init_fixups(spec: &mut RaceSpec, overlay: &OverlayTables) {
    if spec.drivetrain.layout >= 5 {
        reach(Branch::LayoutClamped);
        spec.drivetrain.layout = 0;
    }
    if cardb::gearbox::race_init_refill(spec, &overlay.gear_fill) {
        reach(Branch::GearRefill);
    }
    // 1..=16 on GT2's data; an import's count past 16 is clamped as `engine_block_marked` does
    let n = (spec.engine.curve_points as usize).min(spec.engine.torque_points.len());
    if n >= 2 && spec.engine.torque_points[n - 1] == 0 {
        reach(Branch::TorqueLastPointCopied);
        spec.engine.torque_points[n - 1] = spec.engine.torque_points[n - 2];
    }
    for t in spec.tires.iter_mut() {
        t.lateral.x[0] = 0;
        t.lateral.y[0] = 0;
        let [neg, pos] = &mut t.slip;
        neg.slip[0] = 0;
        neg.force[0] = 0;
        pos.slip[0] = 0;
        pos.force[0] = 0;
        neg.lateral_cap[0] = pos.lateral_cap[0];
        t.load.x[0] = 0;
        t.camber.x[0] = 0;
    }
}

/// The expansion: one car's constants for the drive.
pub fn expand(spec_in: &RaceSpec, cx: &SpecContext<'_>) -> CarSpec<Classic> {
    let mut spec = spec_in.clone();
    race_init_fixups(&mut spec, cx.overlay);
    let spec = &spec;
    let mut c = CarSpec::<Classic>::default();
    c.own = OwnTerms {
        engine_inertia: spec.part_scales.engine_inertia.max(1),
        cg_drop_um: spec.part_scales.cg_drop_um,
    };
    geometry(spec, &mut c);
    c.engine = engine_block(spec);
    drivetrain(spec, cx, &mut c);
    c.ai.drive_class = c.drivetrain.drive.ai_class();
    for a in 0..2 {
        c.tires.0[a].lateral = lateral_curve(&spec.tires[a].lateral);
        slip_curves(&spec.tires[a].slip, &mut c.tires.0[a]);
    }
    c.steering.limit = Ang4096(steer_limit(&c.tires.0[0].lateral, cx.tables) as i16);
    surface_grip(spec, &mut c);
    let grip = axle_grip(spec, cx, &mut c);
    for a in 0..2 {
        load_and_camber(
            &spec.tires[a],
            c.drivetrain.tire_width.0[a].0,
            grip[a],
            &mut c.tires.0[a],
        );
    }
    aero(spec, cx, &mut c);
    brakes(spec, &mut c);
    assists(spec, &mut c);
    steering(spec, cx, &mut c);
    alignment(spec, &mut c);
    inertias(spec, &mut c);
    for a in 0..2 {
        let mut s = spec.suspension[a];
        s.unsprung_mass_x4 = scaled(s.unsprung_mass_x4.into(), spec.part_scales.unsprung).min(255) as u8;
        c.suspension.0[a] = axle_suspension(&s, cx.overlay.spring_map);
        let roll = &mut c.suspension.0[a].anti_roll_rate;
        *roll = scaled(scaled(*roll, spec.part_scales.roll_stiffness), spec.part_scales.roll_axle[a]);
    }
    cg_and_mass(spec, &mut c);
    for a in 0..2 {
        stroke_limits(spec, &mut c, a);
    }
    top_speed_and_brake_term(cx, &mut c);
    c
}

// ---------------------------------------------------------------------------------------------------------
// Geometry (80031954 head)

fn geometry(spec: &RaceSpec, c: &mut CarSpec<Classic>) {
    let b = &spec.body;
    let g = &mut c.geometry;
    let fw = b.front_weight.0;
    let wb = (b.wheelbase.0 << 12) / 1000;
    g.wheelbase = PhysLen(s16(wb));
    g.front_weight_fraction = Q12(s16((fw << 12) / 100));
    let rear = s16(s16(wb) * fw / 100);
    g.front_axle_distance = PhysLen(s16(wb - rear));
    g.rear_axle_distance = PhysLen(rear);
    g.rear_weight_fraction = Q12(s16(4096 - (fw << 12) / 100));
    let off = s16(half(g.rear_axle_distance.0 - g.front_axle_distance.0));
    g.cg_offset = PhysLen(off);
    g.box_half_length = PhysLen(((b.box_length.0 << 12) / 1000) - off - 128);
    g.box_half_width = PhysLen(((b.box_width.0 << 12) / 1000) + off - 128);
    g.half_track = PerAxle([
        PhysLen(s16((b.track[0].0 << 12) / 2000)),
        PhysLen(s16((b.track[1].0 << 12) / 2000)),
    ]);
    g.track = PhysLen(s16(
        g.half_track.0[0].0 * fw / 50 + g.half_track.0[1].0 * (100 - fw) / 50
    ));
    g.frontal_height = PhysLen(s16((b.height.0 << 12) / 1000));
    let w = ((b.width.0 << 12) / 1000) & 0xFFFF;
    g.frontal_width = PhysLen(s16(w - s16(s16(w) / 20)));
}

// ---------------------------------------------------------------------------------------------------------
// Engine block (resident 80075238 + 80074FD8: the car database's `gt2_cardb::engine`)

fn engine_block(spec: &RaceSpec) -> EngineSpec<Classic> {
    let (eb, br) = cardb::engine::engine_block_marked(spec);
    if br.rev_limit_from_curve {
        reach(Branch::RevLimitFromCurve);
    }
    if br.rev_limit_floor {
        reach(Branch::RevLimitFloor);
    }
    if br.turbo {
        reach(Branch::Turbo);
    }
    if br.turbo_second_stage {
        reach(Branch::TurboSecondStage);
    }
    let mut out = EngineSpec::<Classic> {
        idle: Rpm(eb.idle),
        rev_limit: Rpm(eb.rev_limit),
        friction: eb.friction,
        ..Default::default()
    };
    out.turbo.gauge_max = BoostQ12(eb.boost_max);
    for (o, t) in out.turbo.stages.iter_mut().zip(eb.turbo.iter()) {
        *o = BoostStage {
            rpm: Rpm(t.rpm),
            boost: BoostQ12(t.boost),
            b: BoostQ12(t.b),
            curvature: t.curvature,
            kind: t.kind,
        };
    }
    out.torque_curve = Curve {
        points: eb
            .omega
            .into_iter()
            .zip(eb.torque)
            .map(|(w, t)| (EngineSpeedQ12(w), TorqueQ4(t)))
            .collect(),
    };
    out
}

// ---------------------------------------------------------------------------------------------------------
// Drivetrain (80034770, 80075F80, 80075EBC)

fn drive_code(spec: &RaceSpec, dirt: bool) -> (DriveCode, u8, i32, i32) {
    let (mut split, mut limit) = (0i32, 0i32);
    let d = &spec.drivetrain;
    let (code, axle) = match d.layout {
        1 => {
            reach(Branch::DriveFront);
            (DriveCode::Front, 0)
        }
        2 => {
            let mut mode = d.awd_mode;
            split = s16((d.center_split.0 << 12) / 100);
            if dirt {
                reach(Branch::DriveAwdDirt);
                if matches!(mode, 0 | 1 | 3) {
                    split = 2048;
                }
                mode = 4;
            }
            match mode {
                0 => {
                    reach(Branch::DriveAwdMode0);
                    (DriveCode::AwdMode0, 0)
                }
                1 => {
                    reach(Branch::DriveAwdMode1);
                    (DriveCode::AwdMode1, 1)
                }
                2 => {
                    reach(Branch::DriveAwdMode2);
                    if d.center_split.0 >= 50 {
                        split = 4096;
                    }
                    limit = 3136;
                    (DriveCode::AwdMode2, 1)
                }
                3 => {
                    reach(Branch::DriveAwdMode3);
                    split = s16(div_shift(split, 11380, 0));
                    limit = 5880;
                    (DriveCode::AwdMode3, 1)
                }
                4 => {
                    reach(Branch::DriveAwdMode4);
                    (DriveCode::AwdMode4, 1)
                }
                _ => {
                    reach(Branch::DriveAwdOtherMode);
                    (DriveCode::Rear, 1)
                }
            }
        }
        _ => {
            reach(Branch::DriveRear);
            (DriveCode::Rear, 1)
        }
    };
    (code, axle, split, limit)
}

fn drivetrain(spec: &RaceSpec, cx: &SpecContext<'_>, c: &mut CarSpec<Classic>) {
    let (code, axle, split, limit) = drive_code(spec, cx.dirt_course);
    let gb = &spec.gearbox;
    let dt = &mut c.drivetrain;
    dt.drive = code;
    dt.ratio_axle = axle;
    dt.center_split = Q12(split);
    dt.center_limit = Q12(limit);
    // LSD letters -> kinds
    let mut kind = [0u8; 2];
    for (a, k) in kind.iter_mut().enumerate() {
        let letter = spec.lsd.kind[a];
        *k = match cx.overlay.lsd_letters.iter().position(|&l| l == letter) {
            Some(v) => v as u8,
            None => {
                reach(Branch::LsdLetterUnknown);
                letter as u8
            }
        };
    }
    match code {
        DriveCode::Front => {
            if kind[0] == 0 {
                kind[0] = 2;
            }
            kind[1] = 0;
        }
        DriveCode::Rear => {
            kind[0] = 0;
            if kind[1] == 0 {
                kind[1] = 2;
            }
        }
        _ => {
            if kind[0] == 0 {
                kind[0] = 2;
            }
            if kind[1] == 0 {
                kind[1] = 2;
            }
        }
    }
    let l = &spec.lsd;
    for a in 0..2 {
        dt.diff.0[a] = DiffKind::from_code(kind[a]);
        let (i, ac, de) = (l.initial[a] as i32, l.accel[a] as i32, l.decel[a] as i32);
        let (x, y, z) = match kind[a] {
            0..=2 => {
                reach(Branch::DiffOpen);
                (0, 0, 0)
            }
            3 | 4 | 6 => {
                reach(Branch::DiffLsd);
                (kgf_to_q4(i), (ac << 12) / 100, (de << 12) / 100)
            }
            5 => {
                reach(Branch::DiffViscous);
                (q12(i << 12, i << 12), (ac * 160_564) / 40960, 0)
            }
            7 => {
                reach(Branch::DiffTorqueTransfer);
                ((i << 12) / 100, (ac << 12) / 100, (de << 12) / 100)
            }
            _ => {
                reach(Branch::DiffRaw);
                (0, 0, 0)
            }
        };
        // graded parts: what a yaw control moves
        dt.lsd_initial.0[a] = match kind[a] {
            6 | 7 => scaled(x, spec.part_scales.electronics[4]),
            _ => x,
        };
        // graded parts: the lock under power, at most the whole torque (the lock kinds; the others have no such share)
        dt.lsd_accel.0[a] = match kind[a] {
            3 | 4 | 6 | 7 => scaled(y, spec.part_scales.lsd_lock).min(y.max(4096)),
            _ => y,
        };
        dt.lsd_decel.0[a] = z;
    }
    // GT2's arrays hold reverse + 7 gears (`gear_ratios[8]`, `downshift_rpm[6]`): a count past 7 (an import's
    // 8-speed; GT2's data never has one) is taken as 7, never an index past the arrays
    let gc = (gb.gear_count as usize).min(7);
    dt.gear_count = gc as u8;
    let fin = s16(gb.final_drive.0) as i64;
    for i in 0..=gc.min(7) {
        dt.gear_ratios[i] = Q12(((s16(gb.ratios[i].0) as i64 * (fin << 12)) / 1_000_000) as i32);
    }
    for a in 0..2 {
        let t = &spec.tires[a].size;
        let (w, side, r) = tire_radius(t.rim_inches, t.width_code, t.profile.0);
        dt.tire_width.0[a] = PhysLen(w);
        dt.tire_sidewall.0[a] = PhysLen(side);
        dt.wheel_radius.0[a] = PhysLen(r);
        if r != 0 {
            dt.inv_wheel_radius.0[a] = (0x100_0000 / r) as i16;
        }
    }
    let wheel_inertia = [
        spec.drivetrain.wheel_inertia[0] as i32,
        spec.drivetrain.wheel_inertia[1] as i32,
    ];
    for a in 0..2 {
        if wheel_inertia[a] == 0 {
            reach(Branch::WheelInertiaZero);
            continue;
        }
        dt.axle_spin_term.0[a] = div_shift(dt.wheel_radius.0[a].0, wheel_inertia[a] << 4, 0);
        let inv = dt.inv_wheel_radius.0[a] as i32;
        dt.wheel_inertia_term.0[a] = q12(wheel_inertia[a], q12(inv, inv)) as i16;
    }
    if gb.clutch_inertia != 0 {
        let v = gb.clutch_inertia as i32;
        dt.clutch_gain = ((v << 6) / 100) as i16;
        dt.engine_inertia_gain = 0xFEB_0000 / (v << 2);
        let own = c.own.engine_inertia;
        if own != 4096 {
            dt.engine_inertia_gain = ((i64::from(dt.engine_inertia_gain) << 12) / i64::from(own)) as i32;
        }
    } else {
        reach(Branch::ClutchInertiaKept);
    }
    let mut inertia = [0i32; 2];
    for a in 0..2 {
        let d = (spec.drivetrain.drive_inertia[a] as i32) << 4;
        inertia[a] = d * fin as i32 / 1000 + (wheel_inertia[a] << 5);
        dt.axle_inertia.0[a] = inertia[a];
    }
    dt.inv_axle_inertia = div_shift(4096, inertia[0] + inertia[1], 0);
    dt.clutch_rpm = Rpm(s16(gb.clutch_release.0 * 10));
    dt.shift_rpm = Rpm(s16(spec.engine.redline.0 * 100));
    let band = spec.part_scales.band_rpm;
    if band != 0 {
        // graded parts: the shift speed goes with the power band, and stays clear of the rev limit
        let top = dt.shift_rpm.0.max(c.engine.rev_limit.0 - 300);
        dt.shift_rpm = Rpm(s16((dt.shift_rpm.0 + band).clamp(1000, top)));
    }
    let down = spec.part_scales.shift_rpm;
    if down < 0 {
        // a limiter set lower: the box shifts as much sooner, but not down where the clutch lets go
        let least = dt.shift_rpm.0.min(dt.clutch_rpm.0 + 1000);
        dt.shift_rpm = Rpm(s16((dt.shift_rpm.0 + down).max(least)));
    }
    let curve = &c.engine.torque_curve.points;
    let xs: Vec<i32> = curve.iter().map(|p| p.0.0).collect();
    let ys: Vec<i32> = curve.iter().map(|p| p.1.0).collect();
    let mut peak = 0;
    for &w in &xs {
        peak = peak.max(curve_lookup(&xs, &ys, w));
    }
    let dt = &mut c.drivetrain;
    dt.clutch_peak_torque = TorqueQ4(s16((peak * 15) / 10));
    dt.clutch_torque = TorqueQ4(s16(kgf_to_q4(gb.clutch_torque_kgfm as i32)));
    let share = spec.part_scales.shift_time;
    if share != 4096 {
        // graded parts: the engine's drag D alone closes a shift, so D / share in all closes it in that share of the time
        let (drag, share) = (kgf_to_q4(spec.engine.drag_kgfm as i32), share.clamp(1024, 16384));
        dt.clutch_torque = TorqueQ4((dt.clutch_torque.0 + (drag << 12) / share - drag).clamp(0, 32767));
    }
    let r = dt.wheel_radius.0[dt.ratio_axle as usize].0;
    let circ = (r * 25736) >> 12;
    for i in 0..=gc.min(7) {
        dt.revs_per_metre[i] = div_shift(dt.gear_ratios[i].0, circ, 0);
    }
    let idle = c.engine.idle.0;
    if gc == 2 {
        reach(Branch::TwoSpeedBox);
        // (the console's division: a first gear of 0, which no GT2 car has, gives its result and no stop)
        dt.gear_ratios[2] = Q12(div32(s16(gb.ratios[2].0) << 12, s16(gb.ratios[1].0)));
        dt.clutch_rpm = Rpm(s16(idle));
        let mut best = (0, xs.len() - 1);
        for (i, &t) in ys.iter().enumerate() {
            if best.0 < t {
                best = (t, i);
            }
        }
        dt.downshift_rpm[0] = Rpm(s16(spec.engine.rpm_points[best.1].0 * 100));
        return;
    }
    if (dt.clutch_rpm.0 & 0xFFFF) - 500 < idle {
        reach(Branch::ClutchRpmRaised);
        dt.clutch_rpm = Rpm(s16(idle + 500));
    }
    for s in 1..gc {
        let t77 = ((dt.shift_rpm.0 & 0xFFFF) << 12) / 60;
        let t78 = div_shift(dt.gear_ratios[s + 1].0, dt.gear_ratios[s].0, 0);
        let t79 = q12(t77, t78);
        let mut v = t79.wrapping_mul(60);
        if v < 0 {
            v += 4095;
        }
        let v = v >> 12;
        let cl = dt.clutch_rpm.0 & 0xFFFF;
        dt.downshift_rpm[s - 1] = Rpm(s16(if cl + 1000 >= v {
            reach(Branch::DownshiftFromClutch);
            cl + 500
        } else {
            reach(Branch::DownshiftFromRatio);
            v - 500
        }));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Tires (800316A0, 80031488, 80031740, 8003B544, axle grip)

fn lateral_curve(b: &ByteCurve<8>) -> Curve<Ang4096, Q12> {
    Curve {
        points: (0..b.count as usize)
            .map(|i| {
                (
                    Ang4096((((b.x[i] as i32) << 10) / 255) as i16),
                    Q12(s16(((b.y[i] as i32) << 12) / 200)),
                )
            })
            .collect(),
    }
}

fn slip_curves(sides: &[SlipSide; 2], t: &mut AxleTire<Classic>) {
    let [neg, pos] = sides;
    let (p3, p7) = (neg.count as usize, pos.count as usize);
    if p3 == 0 {
        reach(Branch::SlipNoDriveSide);
    }
    let n = (p3 + p7).saturating_sub(1);
    let mut pts = vec![SlipPoint::<Classic>::default(); n.max(p3 + p7)];
    let (mut best, mut peak_drive) = (0, 0);
    for i in 0..p3 {
        let idx = p3 - 1 - i;
        let force = s16(((neg.force[i] as i32) << 12) / 200);
        let slip = s16((-(neg.slip[i] as i32) << 12) / 255);
        if best < force {
            peak_drive = slip;
            best = force;
        }
        pts[idx] = SlipPoint {
            slip: Q12(slip),
            force: Q12(force),
            lateral_cap: Q12(s16(((neg.lateral_cap[i] as i32) << 12) / 200)),
        };
    }
    let (mut best, mut peak_brake) = (0, 0);
    for i in 0..p7 {
        let idx = (p3 + i).wrapping_sub(1);
        let force = s16(((pos.force[i] as i32) << 12) / 200);
        let slip = s16(((pos.slip[i] as i32) << 12) / 255);
        if best < force {
            peak_brake = slip;
            best = force;
        }
        if idx < pts.len() {
            pts[idx] = SlipPoint {
                slip: Q12(slip),
                force: Q12(force),
                lateral_cap: Q12(s16(((pos.lateral_cap[i] as i32) << 12) / 200)),
            };
        }
    }
    pts.truncate(n);
    t.slip = pts;
    t.peak_slip_drive = Q12(peak_drive);
    t.peak_slip_brake = Q12(peak_brake);
}

fn curve_xy(c: &Curve<Ang4096, Q12>) -> (Vec<i16>, Vec<i16>) {
    (
        c.points.iter().map(|p| p.0.0).collect(),
        c.points.iter().map(|p| p.1.0 as i16).collect(),
    )
}

/// Ovl0 `8003B544`: the slip angle (whole degrees -45..45, first best) where cos(angle) x lateral force is largest,
/// as a GT2 angle; at most 341 (30 degrees).
fn steer_limit(lat: &Curve<Ang4096, Q12>, t: &ClassicTables) -> i32 {
    let (x, y) = curve_xy(lat);
    let (mut best, mut deg) = (0, 90);
    for d in -45..46 {
        let a = (d << 12) / 360;
        let v = q12(t.cos(a), lateral_at(&x, &y, a));
        if best < v {
            best = v;
            deg = d;
        }
    }
    if deg == 90 {
        reach(Branch::SteerLimitNoPeak);
    }
    let r = s16((deg << 12) / 360);
    if r >= 342 {
        reach(Branch::SteerLimitClamped);
        341
    } else {
        r
    }
}

fn surface_grip(spec: &RaceSpec, c: &mut CarSpec<Classic>) {
    for (i, g) in spec.surface_grip.iter().enumerate() {
        let (grip, inv) = if g.0 == 0 {
            reach(Branch::SurfaceGripDefault);
            (256, 256)
        } else {
            ((g.0 << 8) / 100, 25600 / g.0)
        };
        c.surface_grip.grip[i] = grip as u16;
        c.surface_grip.inverse[i] = inv as u16;
    }
}

/// The compound's wear terms, the axle grips (Q12) and the AI constants built from them.
fn axle_grip(spec: &RaceSpec, cx: &SpecContext<'_>, c: &mut CarSpec<Classic>) -> [i32; 2] {
    let mut g = [0i32; 2];
    for a in 0..2 {
        let v = spec.tires[a].compound_grip as i32;
        g[a] = if v != 0 {
            v
        } else {
            reach(Branch::CompoundGripDefault);
            100
        };
        let r = if g[a] < 175 {
            reach(Branch::CompoundBelow175);
            ((g[a] - 175) << 12) / 100
        } else {
            reach(Branch::CompoundFrom175);
            ((g[a] - 175) << 12) / 50
        };
        let mut r = r + 4096;
        if r < 512 {
            reach(Branch::CompoundFloor);
            r = 512;
        }
        c.tire_wear.grip_scale.0[a] = ((r << 3) / 100) as i16;
        c.tire_wear.wear_rate.0[a] = ((((r << 3) + r) * 4 - r) / 100) as i16;
    }
    for a in 0..2 {
        g[a] = (g[a] << 12) / 100;
    }
    // the fitted tires' own scales (not GT2's): neutral scales skip every line below
    let ts = spec.tire_scales;
    c.tire_wear.cold_start = ts.cold.max(0);
    if ts.wear != 4096 {
        let f = |v: i16| (i64::from(v) * i64::from(ts.wear.max(0)) >> 12).clamp(0, i64::from(i16::MAX)) as i16;
        for a in 0..2 {
            c.tire_wear.grip_scale.0[a] = f(c.tire_wear.grip_scale.0[a]);
            c.tire_wear.wear_rate.0[a] = f(c.tire_wear.wear_rate.0[a]);
        }
    }
    if ts.grip != 4096 {
        for a in 0..2 {
            g[a] = (i64::from(g[a]) * i64::from(ts.grip.max(0)) >> 12) as i32;
        }
    }
    for a in 0..2 {
        let ch = spec.body.chassis_grip[a].0;
        let ch = if ch != 0 {
            ch
        } else {
            reach(Branch::ChassisGripDefault);
            100
        };
        g[a] = ch * g[a] / 100;
    }
    let class = c.ai.drive_class as usize;
    if cx.driver == SpecDriver::Ai {
        reach(Branch::AiGripScaled);
        for a in 0..2 {
            let e = cx.event_ai_grip[class][a] as i32;
            let e = if e != 0 {
                e
            } else {
                reach(Branch::AiGripDefault);
                100
            };
            g[a] = e * g[a] / 100;
        }
    }
    let m = cx.ai_grip_mix[class] as i32;
    let t57 = wsum(m, g[0], 4096 - m, g[1], 0) as i32;
    let t58 = q12(t57, GRAVITY);
    c.ai.inv_decel = div_shift(4096, t58, 0) as i16;
    let b0 = curve_cap_at_zero(&c.tires.0[0]);
    let b1 = curve_cap_at_zero(&c.tires.0[1]);
    let t76 = s16(b0) + s16(b1);
    c.ai.lateral_grip = q12(half(t76), t58);
    c.ai.inv_lateral_grip = div_shift(4096, c.ai.lateral_grip, 0) as i16;
    g
}

/// The lateral cap curve (slip -> cap) at zero slip (`8003D7F4` on the tire block's second slip table).
fn curve_cap_at_zero(t: &AxleTire<Classic>) -> i32 {
    let x: Vec<i16> = t.slip.iter().map(|p| p.slip.0 as i16).collect();
    let y: Vec<i16> = t.slip.iter().map(|p| p.lateral_cap.0 as i16).collect();
    curve_s16(&x, &y, 0)
}

fn load_and_camber(tire: &cardb::Tire, width: i32, grip: i32, t: &mut AxleTire<Classic>) {
    let l = &tire.load;
    t.load = Curve {
        points: (0..l.count as usize)
            .map(|i| {
                let x = width.wrapping_mul((l.x[i] as i32 * 0x31_0010) / 4096) >> 12;
                let y = q12(grip, x).wrapping_mul(l.y[i] as i32) / 200;
                (ForceQ4(x), y)
            })
            .collect(),
    };
    let cb = &tire.camber;
    t.camber = Curve {
        points: (0..cb.count as usize)
            .map(|i| {
                (
                    Ang4096((cb.x[i] as i32 * 227 / 255) as i16),
                    Q12(s16(((cb.y[i] as i32) << 12) / 200)),
                )
            })
            .collect(),
    };
}

// ---------------------------------------------------------------------------------------------------------
// Aero, brakes, assists, steering, alignment, inertias

fn aero(spec: &RaceSpec, cx: &SpecContext<'_>, c: &mut CarSpec<Classic>) {
    let area = q12(c.geometry.frontal_width.0, c.geometry.frontal_height.0);
    let coef = |pct: i32| q12(area, q12(half(cx.air_factor), (pct << 12) / 100));
    let b = &spec.body;
    let a = &mut c.aero;
    a.drag_coef = coef(b.drag.0);
    a.downforce_coef = PerAxle([coef(b.downforce[0].0), coef(b.downforce[1].0)]);
    a.drag_coef += (a.downforce_coef.0[0] + a.downforce_coef.0[1]) / 10;
}

fn brakes(spec: &RaceSpec, c: &mut CarSpec<Classic>) {
    let b = &spec.brakes;
    let br = &mut c.brakes;
    br.max_torque = PerAxle([
        TorqueQ4(n98(b.torque[0] as i32, 3)),
        TorqueQ4(n98(b.torque[1] as i32, 3)),
    ]);
    br.handbrake_torque = TorqueQ4(n98(b.handbrake as i32, 3));
    if b.torque[0] != 0 && b.torque[1] != 0 {
        reach(Branch::BrakeRatios);
        for a in 0..2 {
            br.radius_ratio.0[a] = div_shift(c.drivetrain.wheel_radius.0[a].0, br.max_torque.0[a].0, 0) as i16;
        }
    } else {
        reach(Branch::BrakeAxleMissing);
    }
    br.abs_gain = PerAxle([
        Q12(((b.balance[0] as i32) << 12) / 10),
        Q12(((b.balance[1] as i32) << 12) / 10),
    ]);
}

fn assists(spec: &RaceSpec, c: &mut CarSpec<Classic>) {
    let s = &spec.assists;
    let a = &mut c.assists;
    let [asc_gain, asc_from, tcs_relief, tcs_gain, _] = spec.part_scales.electronics;
    // (graded parts; a value with none on stays GT2's, its wrap with it)
    let by = |v: i32, part: i32| if part == ONE { v } else { scaled(v, part).min(i16::MAX.into()) };
    a.asc = [
        by(((s.asc_term as i32) << 12) / 100, asc_gain) as i16,
        by(((s.asc_level as i32) << 12) / 100, asc_from) as i16,
    ];
    a.tcs_gain = by(((s.tcs_level as i32) << 12) / 10, tcs_relief) as i16;
    a.tcs_speed_term = (((s.tcs_speed_term as i32) << 12) / 100) as i16;
    a.tcs_target = Q12(by(((s.tcs_target as i32) << 12) / 10, tcs_gain));
}

fn steering(spec: &RaceSpec, cx: &SpecContext<'_>, c: &mut CarSpec<Classic>) {
    let s = &spec.steering;
    let st = &mut c.steering;
    st.angle_b = Ang4096(((s.angle_b.0 << 12) / 360) as i16);
    st.max_angle = Ang4096(((s.max_angle.0 << 12) / 360) as i16);
    st.analog_rate = Ang4096(((((s.angle_limit_x10 as i32) * 5) << 13) / 360) as i16);
    if cx.dirt_course {
        reach(Branch::DirtAnalogRate);
        st.analog_rate = Ang4096(1479);
    }
    if s.band_count == 0 {
        reach(Branch::NoSteerBands);
    }
    st.bands = (0..s.band_count as usize)
        .map(|i| SteerBand {
            speed: ((s.speed_bands[i] as i32) << 7) as i16,
            angle: Ang4096((((s.angle_bands[i] as i32) << 12) / 1800) as i16),
        })
        .collect();
    let g = &c.geometry;
    let sum = g.front_axle_distance.0 + g.rear_axle_distance.0;
    let ht = g.half_track.0[0].0;
    st.ackermann = [
        (cx.tables.atan2s(sum, sum - ht) << 3) as i16,
        (cx.tables.atan2s(sum, sum + ht) << 3) as i16,
    ];
}

fn alignment(spec: &RaceSpec, c: &mut CarSpec<Classic>) {
    for a in 0..2 {
        let s = &spec.suspension[a];
        c.alignment.camber.0[a] = Ang4096((-((s.camber.0 << 12) / 360) / 10) as i16);
        c.alignment.toe.0[a] = (s.toe as i32 - 128) as i16;
    }
}

fn inertias(spec: &RaceSpec, c: &mut CarSpec<Classic>) {
    let b = &spec.body;
    let g = &c.geometry;
    let m = &mut c.mass;
    let floor = |v: i32, br: Branch| {
        if v < 12000 {
            reach(br);
            12000
        } else {
            v
        }
    };
    if b.yaw_inertia_x400 != 0 {
        reach(Branch::YawInertia);
        m.inv_yaw_inertia = div_shift(652, floor(b.yaw_inertia_x400 as i32 * 400, Branch::YawInertiaFloor), 7);
    } else {
        reach(Branch::YawInertiaKept);
    }
    if b.pitch_inertia_x400 != 0 {
        reach(Branch::PitchInertia);
        let v = b.pitch_inertia_x400 as i32 * 400;
        m.inv_pitch_inertia = PerAxle([
            div_shift(g.front_axle_distance.0, v, 4),
            div_shift(g.rear_axle_distance.0, v, 4),
        ]);
    } else {
        reach(Branch::PitchInertiaKept);
    }
    if b.roll_inertia_x400 != 0 {
        reach(Branch::RollInertia);
        let v = floor(b.roll_inertia_x400 as i32 * 400, Branch::RollInertiaFloor);
        m.inv_roll_inertia = PerAxle([
            div_shift(g.half_track.0[0].0, v, 4),
            div_shift(g.half_track.0[1].0, v, 4),
        ]);
    } else {
        reach(Branch::RollInertiaKept);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Suspension (80030F40, 80030D4C, 800312A8), CG terms and mass

/// Ovl0 `80030D4C`: the damper's square-root fit through (speed s2, force s5) and (speed s1, force s4); zeros when
/// the points do not give one.
fn damper_fit(s2: i32, s5: i32, s1: i32, s4: i32) -> DamperFit {
    let none = DamperFit::default();
    if s5 == 0 || s4 == 0 || s2 == 0 || s1 == 0 || s2 >= s1 || s4 <= s5 {
        reach(Branch::DamperFitSkipped);
        return none;
    }
    let s3 = q12(s5, s1) - q12(s4, s2);
    if s3 <= 0 {
        reach(Branch::DamperFitSkipped);
        return none;
    }
    let s0 = q12(q12(s5, s5), s1) - q12(q12(s4, s4), s2);
    if s0 > 0 {
        reach(Branch::DamperFitSkipped);
        return none;
    }
    reach(Branch::DamperFit);
    let t12 = div_shift(q12(q12(s5, s4), s4 - s5), s3, 0);
    let t13 = div_shift(s0, s3 << 1, 0);
    let gain = isqrt(t12, 6).unwrap_or(0);
    let t16 = div_shift(q12(t13, t13), t12, 0);
    let t17 = isqrt(t16, 6).unwrap_or(0);
    DamperFit {
        offset: -t16,
        base: q12(-gain, t17),
        gain,
    }
}

fn damper(d: &SpecDamper, scale: i32) -> DamperFit {
    let r_s4 = div32(0x64000, scale);
    let low_speed = q12(r_s4, s16(((d.low_speed as i32) << 12) / 100));
    let high_speed = q12(r_s4, s16(((d.high_speed as i32) << 12) / 100));
    damper_fit(
        s16(low_speed),
        n98(d.low_force as i32, 2),
        s16(high_speed),
        n98(d.high_force as i32, 2),
    )
}

fn axle_suspension(s: &cardb::AxleSuspension, spring_map: [u8; 2]) -> AxleSuspension<Classic> {
    let (lo, hi) = (spring_map[0] as i32, spring_map[1] as i32);
    let k = lo + ((s.spring as i32 - 10) * (hi - lo)) / 245;
    let scale = s.damper_speed_scale as i32;
    if scale == 0 {
        reach(Branch::DamperScaleZero);
    }
    let v2 = s.bump_rubber as i32;
    let t = ((v2 * 49) << 12) + v2;
    AxleSuspension {
        spring_rate: 3920 * k,
        bound: damper(&s.bound, scale),
        rebound: damper(&s.rebound, scale),
        anti_roll_rate: n98(s.stabilizer as i32, 3),
        bump_rubber_rate: ((t + (t << 2)) << 4) >> 12,
        unsprung_mass: MassQ4(s.unsprung_mass_x4 as i32),
        unsprung_weight: ForceQ4((s.unsprung_mass_x4 as i32 * 160_564) >> 14),
        ..Default::default()
    }
}

fn cg_and_mass(spec: &RaceSpec, c: &mut CarSpec<Classic>) {
    let b = &spec.body;
    let g = &mut c.geometry;
    let h = [
        s16((b.ride_height[0].0 << 12) / 1000),
        s16((b.ride_height[1].0 << 12) / 1000),
    ];
    g.ride_height = PerAxle([PhysLen(h[0]), PhysLen(h[1])]);
    let hm = ((h[0] * g.front_weight_fraction.0) >> 12) + ((h[1] * g.rear_weight_fraction.0) >> 12);
    g.mean_ride_height = PhysLen(s16(hm));
    let mut r = s16(hm);
    if r >= 820 {
        reach(Branch::RideHeightCap);
        r = 819;
    }
    let mut corr = (((((((r - 225) * 230) / 594) + 50) & 0xFFFF) - 150) << 12) / 1000;
    if (corr << 16) < 0 {
        reach(Branch::CgTermNegative);
        corr = 0;
    }
    let mut hh = s16(corr + hm);
    if c.own.cg_drop_um != 0 {
        // graded parts: the center of gravity lowered (um -> m Q12)
        hh = (hh - (i64::from(c.own.cg_drop_um) * 4096 / 1_000_000) as i32).max(1);
    }
    g.roll_moment_arm = Q12(s16(half(div_shift(hh, g.track.0, 0))));
    g.pitch_moment_arm = Q12(s16(half(div_shift(hh, g.wheelbase.0, 0))));
    let m = mass_floor(b.weight.0);
    let mp = &mut c.mass;
    mp.mass = MassQ4(s16(m << 2));
    mp.inv_mass = s16(div_shift(4096, (m << 18) >> 16, 0));
    mp.weight = ForceQ4(q12(mp.mass.0, GRAVITY));
    let w2 = mp.mass.0 - ((c.suspension.0[0].unsprung_mass.0 + c.suspension.0[1].unsprung_mass.0) << 1);
    if w2 > 0 {
        reach(Branch::SprungMass);
        mp.inv_sprung_mass = s16(div_shift(4096, w2, 0));
        let wf = q12(w2, GRAVITY);
        mp.sprung_weight = PerAxle([
            ForceQ4(q12(wf, g.front_weight_fraction.0)),
            ForceQ4(q12(wf, g.rear_weight_fraction.0)),
        ]);
        let t166 = div_shift(w2, mp.mass.0, 0);
        g.roll_moment_arm = Q12(s16(w2.wrapping_mul(g.roll_moment_arm.0) >> 12));
        g.pitch_moment_arm = Q12(s16(t166.wrapping_mul(g.pitch_moment_arm.0) >> 12));
    } else {
        reach(Branch::SprungMassNone);
    }
}

/// Ovl0 `800312A8`: the stroke limits from the static deflection, the ride height, the wheel radius and the
/// travels (16-bit arithmetic as GT2 stores it).
fn stroke_limits(spec: &RaceSpec, c: &mut CarSpec<Classic>, a: usize) {
    let radius = c.drivetrain.wheel_radius.0[a].0;
    let ride = c.geometry.ride_height.0[a].0;
    let sprung = c.mass.sprung_weight.0[a].0;
    let s = &mut c.suspension.0[a];
    if s.spring_rate != 0 {
        s.static_deflection = PhysLen(s16(-div_shift(half(sprung), s.spring_rate, 0)));
    } else {
        reach(Branch::SpringZero);
    }
    let dfl = s.static_deflection.0;
    s.stroke_ref = PhysLen(s16(dfl + radius - ride));
    let stroke_min = s16(dfl - ride);
    s.stroke_min = PhysLen(stroke_min);
    let bump = (spec.suspension[a].bump_travel.0 << 12) / 1000;
    let lim = if ride < bump {
        reach(Branch::BumpTravelCap);
        ride
    } else {
        bump
    };
    s.bump_stop_start = PhysLen(s16(stroke_min + lim));
    let droop = s16(stroke_min + ride + (spec.suspension[a].droop_travel.0 << 12) / 1000);
    let cap = div_shift(s.unsprung_weight.0, s.spring_rate, 0);
    s.stroke_max_droop = PhysLen(if cap < droop {
        reach(Branch::DroopCap);
        s16(cap)
    } else {
        droop
    });
}

// ---------------------------------------------------------------------------------------------------------
// Top speed estimate and the brake term (80030C08, 800308FC)

fn top_speed_and_brake_term(cx: &SpecContext<'_>, c: &mut CarSpec<Classic>) {
    let dt = &c.drivetrain;
    let gc = (dt.gear_count as usize).min(7);
    let mut top = div_shift(
        ((c.engine.rev_limit.0 & 0xFFFF) << 12) / 60,
        dt.revs_per_metre[gc.min(7)],
        0,
    );
    let a = q12(c.brakes.max_torque.0[0].0, dt.inv_wheel_radius.0[0] as i32);
    let b = q12(c.brakes.max_torque.0[1].0, dt.inv_wheel_radius.0[1] as i32);
    c.ai.brake_decel_term = div_shift(c.mass.mass.0, (a + b).wrapping_mul(4), 0);
    if gc == 1 {
        reach(Branch::TopSpeedOneSpeed);
        c.ai.top_speed_estimate = SpeedQ12(0x32028);
        return;
    }
    let ex: Vec<i32> = c.engine.torque_curve.points.iter().map(|p| p.0.0).collect();
    let ey: Vec<i32> = c.engine.torque_curve.points.iter().map(|p| p.1.0).collect();
    let rx: Vec<i32> = cx.rolling.speed_curve.iter().map(|p| p.0).collect();
    let ry: Vec<i32> = cx.rolling.speed_curve.iter().map(|p| p.1).collect();
    let n = mulsh_floor64(top, 0x3999, 12) as i32;
    let (mut gear, mut cnt, mut i, mut acc) = (1usize, 1usize, 0i32, 0i32);
    let step = n / 500 + 1;
    let (drag, down) = (c.aero.drag_coef, c.aero.downforce_coef.0);
    let weight = c.mass.weight.0;
    while i < n {
        let a = (((acc << 3) - i) << 3).wrapping_add(i) << 1;
        let revs = dt.revs_per_metre[gear];
        let t = q12(a, revs);
        let lim = t.wrapping_mul(60) / 4096;
        let z = q12(curve_lookup(&ex, &ey, t), q12(25736, revs));
        let m = a.abs() >> 5;
        let m = m.wrapping_mul(m) >> 12;
        let u = down[0].wrapping_mul(m) >> 12;
        let w = down[1].wrapping_mul(m) >> 12;
        let k = q12(cx.rolling.tarmac, curve_lookup(&rx, &ry, a));
        let k = q12(weight + u + w, k);
        if k + (drag.wrapping_mul(m) >> 12) < z {
            top = a;
        }
        if cnt < gc && (dt.shift_rpm.0 & 0xFFFF) < lim {
            gear += 1;
            cnt += 1;
        }
        acc += step * 8 + step;
        i += step;
    }
    if top
        != div_shift(
            ((c.engine.rev_limit.0 & 0xFFFF) << 12) / 60,
            dt.revs_per_metre[gc.min(7)],
            0,
        )
    {
        reach(Branch::TopSpeedFound);
    }
    if gear > 1 {
        reach(Branch::TopSpeedUpshift);
    }
    c.ai.top_speed_estimate = SpeedQ12(top);
}

#[cfg(test)]
mod tests;
