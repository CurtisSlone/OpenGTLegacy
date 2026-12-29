//! GT2's car builder on the car rows: a car's stock tune (GT2's `80076ED0`), and a tune to the race spec the
//! expansion reads (`800762F8` + `80077124`, the write-back `800770BC`). GT2's integer steps in GT2's order:
//! byte arithmetic wraps, the signed-byte percent scaling truncates toward zero. The rows are those of
//! `gt2-classic-cars` (`gt2_rows::CarRows`, one field per stored value).

use ovol::models::records::gt2_rows::{self as rows, CarRows, DbCar};
use vehicle::fields::{self, EngineCurve};
use vehicle::fit::interp;
use vehicle::rows::{MissingRow, PartRows, row};

use super::race_spec::{
    self as rs, Assists, AxleSuspension, BoostStage, Brakes, ByteCurve, Damper, Deg10, Degrees, Kg, Mm, Percent,
    RaceSpec, Ratio1000, Rpm10, Rpm100, SlipSide, Steering, Tire,
};
use super::tune::{FrontRear, PartKind, SetupFlags, Tune, TuneSettings};

/// A builder failure: a part index with no row in its table, or a car not in the database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// The table (its layout name) has no row at this index.
    MissingPart { table: &'static str, index: u16 },
    /// No car with this code in the GT mode database.
    NoCar(u32),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BuildError::MissingPart { table, index } => write!(f, "the {table} table has no row {index}"),
            BuildError::NoCar(c) => write!(f, "car {c:#x} is not in GT2's car database"),
        }
    }
}

impl std::error::Error for BuildError {}

impl From<MissingRow> for BuildError {
    fn from(e: MissingRow) -> BuildError {
        BuildError::MissingPart { table: e.table, index: e.index }
    }
}

/// A tire from its size and compound rows.
pub fn tire(sz: &rows::DbTireSize, cp: &rows::DbTireCompound) -> Tire {
    let side = |slip: [u8; 6], force: [u8; 6], lateral_cap: [u8; 6]| SlipSide {
        count: 6,
        slip,
        force,
        lateral_cap,
    };
    Tire {
        size: rs::TireSize {
            rim_inches: sz.rim,
            width_code: sz.width,
            profile: Percent(i32::from(sz.profile)),
        },
        compound_grip: cp.grip,
        lateral: ByteCurve {
            count: 8,
            x: [
                cp.unread_0c,
                cp.lat_x1,
                cp.lat_x2,
                cp.lat_x3,
                cp.lat_x4,
                cp.lat_x5,
                cp.lat_x6,
                cp.lat_x7,
            ],
            y: [
                cp.unread_14,
                cp.lat_y1,
                cp.lat_y2,
                cp.lat_y3,
                cp.lat_y4,
                cp.lat_y5,
                cp.lat_y6,
                cp.lat_y7,
            ],
        },
        slip: [
            side(
                [cp.unread_1c, cp.s1_x1, cp.s1_x2, cp.s1_x3, cp.s1_x4, cp.s1_x5],
                [cp.unread_22, cp.s1_y1, cp.s1_y2, cp.s1_y3, cp.s1_y4, cp.s1_y5],
                [cp.unread_28, cp.s1_z1, cp.s1_z2, cp.s1_z3, cp.s1_z4, cp.s1_z5],
            ),
            side(
                [cp.unread_2e, cp.s2_x1, cp.s2_x2, cp.s2_x3, cp.s2_x4, cp.s2_x5],
                [cp.unread_34, cp.s2_y1, cp.s2_y2, cp.s2_y3, cp.s2_y4, cp.s2_y5],
                [cp.s2_z0, cp.s2_z1, cp.s2_z2, cp.s2_z3, cp.s2_z4, cp.s2_z5],
            ),
        ],
        load: ByteCurve {
            count: 4,
            x: [cp.unread_04, cp.load_x1, cp.load_x2, cp.load_x3],
            y: [cp.unread_08, cp.load_y1, cp.load_y2, cp.load_y3],
        },
        camber: ByteCurve {
            count: 4,
            x: [0, 130, 164, 255],
            y: [200, 172, 166, 148],
        },
    }
}

/// `(s8)dst * (s8)src / 100`, truncating, stored as a byte (GT2's `800777F4` on byte operands).
#[inline]
fn pct8(dst: u8, src: u8) -> u8 {
    ((dst as i8 as i32 * src as i8 as i32) / 100) as u8
}

/// The rows a tune has fitted, found once in GT2's tables (GT2's 0xC4 context).
pub fn fitted_rows(db: &CarRows, t: &Tune) -> Result<PartRows, BuildError> {
    Ok(PartRows::resolve(db, &t.parts.0)?)
}

/// A car's row by its code (the car table is in code order).
pub fn car_row(db: &CarRows, car: u32) -> Result<&DbCar, BuildError> {
    db.cars
        .binary_search_by_key(&car, |c| c.id)
        .map(|i| &db.cars[i])
        .map_err(|_| BuildError::NoCar(car))
}

/// A car row's stock parts, in the set-up's slot order.
pub fn stock_parts(c: &DbCar) -> super::tune::PartStages {
    super::tune::PartStages(vehicle::rows::stock_parts(c))
}

/// GT2's stock set-up of a GT mode car (`80076ED0` on a car row, no shop items): the car's parts, each part's
/// default settings, toe 128, the GT-mode flag and the maker byte.
pub fn stock_setup(db: &CarRows, car: &DbCar) -> Result<Tune, BuildError> {
    stock_setup_parts(db, stock_parts(car), car.maker)
}

/// [`stock_setup`] on a record's own parts and the byte the set-up copies as its maker.
pub fn stock_setup_parts(db: &CarRows, parts: super::tune::PartStages, maker: u8) -> Result<Tune, BuildError> {
    let mut t = Tune::default();
    t.parts = parts;
    let p = |k: PartKind| t.parts.get(k);
    let g = row(&db.gear, "DbGear", p(PartKind::Gear))?;
    let rm = row(&db.racing_modify, "DbRacingModify", p(PartKind::RacingModify))?;
    let tk = row(&db.turbo_kit, "DbTurboKit", p(PartKind::TurboKit))?;
    let su = row(&db.suspension, "DbSuspension", p(PartKind::Suspension))?;
    let bc = row(&db.brake_controller, "DbBrakeController", p(PartKind::BrakeController))?;
    let l = row(&db.lsd, "DbLsd", p(PartKind::Lsd))?;
    let dt = row(&db.drivetrain, "DbDrivetrain", p(PartKind::Drivetrain))?;
    let asc = row(&db.asc, "DbAsc", p(PartKind::Asc))?;
    let tcs = row(&db.tcs, "DbTcs", p(PartKind::Tcs))?;
    let w = row(&db.wheel, "DbWheel", p(PartKind::Wheel))?;
    stock_settings(
        &mut t,
        maker,
        StockRows {
            g,
            rm,
            tk,
            su,
            bc,
            l,
            dt,
            asc,
            tcs,
            w,
        },
    );
    Ok(t)
}

/// The stock set-up of a presented car's own row set ([`stock_setup`] on its rows; the part indices are unused).
pub fn stock_setup_set(r: &vehicle::CarRowSet) -> Tune {
    let mut t = Tune::default();
    t.parts = stock_parts(&r.car);
    let p = &r.parts;
    let rows = StockRows {
        g: &p.gear,
        rm: &p.racing_modify,
        tk: &p.turbo,
        su: &p.suspension,
        bc: &p.brake_controller,
        l: &p.lsd,
        dt: &p.drivetrain,
        asc: &p.asc,
        tcs: &p.tcs,
        w: &p.wheel,
    };
    stock_settings(&mut t, r.car.maker, rows);
    t
}

/// The rows a stock set-up reads.
struct StockRows<'a> {
    g: &'a rows::DbGear,
    rm: &'a rows::DbRacingModify,
    tk: &'a rows::DbTurboKit,
    su: &'a rows::DbSuspension,
    bc: &'a rows::DbBrakeController,
    l: &'a rows::DbLsd,
    dt: &'a rows::DbDrivetrain,
    asc: &'a rows::DbAsc,
    tcs: &'a rows::DbTcs,
    w: &'a rows::DbWheel,
}

/// The stock set-up's flags, maker and each part's default settings.
fn stock_settings(t: &mut Tune, maker: u8, r: StockRows<'_>) {
    let StockRows {
        g,
        rm,
        tk,
        su,
        bc,
        l,
        dt,
        asc,
        tcs,
        w,
    } = r;
    t.write_back.flags.0 |= SetupFlags::GT_MODE;
    t.write_back.maker = maker;
    let s = &mut t.settings;
    gear_defaults(s, g);
    racing_modify_defaults(s, rm);
    turbo_defaults(s, tk);
    suspension_defaults(s, su);
    s.toe = FrontRear::new(128, 128);
    brake_controller_defaults(s, bc);
    lsd_defaults(s, l);
    s.awd_split = dt.center_split;
    s.asc = asc.default;
    s.tcs = tcs.default;
    t.wheel = w.id | ((u32::from(w.variant) & 31) << 8);
}

// Each part's default settings (resident `80076150`, the copy descriptors of `80076ED0`): what a stock set-up starts
// with and what fitting the part writes ([`super::fit`]).

/// The gearbox's: its ratios, final drive and auto level.
pub(super) fn gear_defaults(s: &mut TuneSettings, g: &rows::DbGear) {
    s.gear_ratios = fields::gear_ratios(g);
    s.final_drive = g.final_default;
    s.auto_gear_level = g.auto_level;
}

/// The racing modification's: its downforce.
pub(super) fn racing_modify_defaults(s: &mut TuneSettings, rm: &rows::DbRacingModify) {
    s.downforce = FrontRear::new(rm.cl_f, rm.cl_r);
}

/// The turbo kit's: its six boost shape bytes.
pub(super) fn turbo_defaults(s: &mut TuneSettings, tk: &rows::DbTurboKit) {
    s.turbo = [tk.s1_boost, tk.s1_rpm, tk.s1_lag, tk.s2_boost, tk.s2_rpm, tk.s2_lag];
}

/// The suspension's (the toe is set by the callers, not by this copy).
pub(super) fn suspension_defaults(s: &mut TuneSettings, su: &rows::DbSuspension) {
    s.camber = FrontRear::new(su.camber_f, su.camber_r);
    s.ride_height = FrontRear::new(su.ride_f, su.ride_r);
    s.spring = FrontRear::new(su.spring_f, su.spring_r);
    s.damper_scale = FrontRear::new(su.damper_speed_f, su.damper_speed_r);
    // bound front, rebound front, bound rear, rebound rear: each the low then the high default step
    let d = fields::dampers(su);
    for (k, d) in d.iter().enumerate() {
        (s.dampers[2 * k], s.dampers[2 * k + 1]) = (d.low.default, d.high.default);
    }
    let [front, rear] = fields::stabilizers(su);
    s.stabilizer = FrontRear::new(front.range.default, rear.range.default);
}

/// The brake controller's: both axles take its one default step.
pub(super) fn brake_controller_defaults(s: &mut TuneSettings, bc: &rows::DbBrakeController) {
    s.brake_balance = FrontRear::new(bc.default, bc.default);
}

/// The LSD's.
pub(super) fn lsd_defaults(s: &mut TuneSettings, l: &rows::DbLsd) {
    s.lsd_initial = FrontRear::new(l.initial_f, l.initial_r);
    s.lsd_accel = FrontRear::new(l.accel_f, l.accel_r);
    s.lsd_decel = FrontRear::new(l.decel_f, l.decel_r);
}

/// What a spec build writes back into the set-up (`800770BC`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriteBack {
    pub engine_sound: u16,
    /// The muffler's stage, + 4 with a turbo kit fitted.
    pub muffler_sound: u8,
    /// The set-up flags with the turbo bit set when the fitted turbo kit has a boost gauge.
    pub flags: u8,
}

impl WriteBack {
    /// Into the set-up (`80077098`).
    pub fn apply(self, t: &mut Tune) {
        t.write_back.engine_sound = self.engine_sound;
        t.write_back.muffler_sound = self.muffler_sound;
        t.write_back.flags = SetupFlags(self.flags);
    }
}

/// The race spec of a tune (`800762F8` + `80077124`) and what `800770BC` writes back.
pub fn race_spec(db: &CarRows, t: &Tune) -> Result<(RaceSpec, WriteBack), BuildError> {
    Ok(race_spec_fitted(&fitted_rows(db, t)?, t))
}

/// [`race_spec`] on rows already found.
pub fn race_spec_fitted(f: &PartRows, t: &Tune) -> (RaceSpec, WriteBack) {
    let s = &t.settings;
    let flags = t.write_back.flags.0;
    let mut sp = RaceSpec::default();

    // The upgrades' power product, in GT2's kind order.
    let mut mult: i64 = 1000;
    for b in [
        f.port_polish.power_pct,
        f.engine_balance.power_pct,
        f.displacement.power_pct,
        f.computer.power_pct,
        f.na_tune.power_pct,
        f.turbo.power_pct,
        f.muffler.power_pct,
        f.intercooler.power_pct,
    ] {
        let pm = if b == 255 { 519 } else { i64::from(b) + 100 };
        mult = mult * pm / 100;
    }

    // Body.
    let (c, rm, lw) = (&f.chassis, &f.racing_modify, &f.lightweight);
    let b = &mut sp.body;
    b.width = Mm(i32::from(rm.width as i16));
    b.height = Mm(i32::from(c.height as i16));
    b.wheelbase = Mm(i32::from(c.wheelbase as i16));
    b.front_weight = Percent(i32::from(c.front_weight));
    b.track = [Mm(i32::from(rm.track_f as i16)), Mm(i32::from(rm.track_r as i16))];
    let w1 = ((u32::from(c.mass) * u32::from(lw.mass_factor)) / 1000) as u16;
    b.weight = Kg(((i32::from(w1 as i16) * i32::from(rm.mass_factor)) / 100) as i16 as i32);
    let yaw = pct8(c.yaw_inertia, rm.mass_factor);
    b.yaw_inertia_x400 = ((u32::from(yaw) * u32::from(lw.mass_factor)) / 1000) as u8;
    b.pitch_inertia_x400 = c.pitch_inertia;
    b.roll_inertia_x400 = pct8(pct8(c.roll_inertia, lw.roll_factor), rm.roll_factor);
    b.ride_height = [Mm(i32::from(s.ride_height.front)), Mm(i32::from(s.ride_height.rear))];
    b.chassis_grip = [Percent(i32::from(c.grip_f)), Percent(i32::from(c.grip_r))];
    b.chassis_unknown_19 = c.unread_13;
    b.drag = Percent(i32::from(rm.cd));
    b.downforce = [
        Percent(i32::from(s.downforce.front)),
        Percent(i32::from(s.downforce.rear)),
    ];

    // Engine.
    let e = &f.engine;
    let (eb, na, tk) = (&f.engine_balance, &f.na_tune, &f.turbo);
    let EngineCurve { rpm, torque } = EngineCurve::of(e);
    let en = &mut sp.engine;
    en.idle = Rpm10(i32::from(e.idle));
    en.redline = Rpm100(i32::from(
        e.redline.wrapping_add(na.rev_add).wrapping_add(tk.redline_add as u8),
    ));
    en.rev_limit = Rpm100(i32::from(
        e.rev_limit
            .wrapping_add(eb.rev_add)
            .wrapping_add(na.rev_add)
            .wrapping_add(tk.rev_add as u8),
    ));
    en.curve_points = e.n_points;
    for i in 0..16 {
        en.rpm_points[i] = Rpm100(i32::from(rpm[i].wrapping_add(eb.rpm_add).wrapping_add(na.rpm_add)));
    }
    en.torque_points = torque;
    let (fw, cl, ps, dt) = (&f.flywheel, &f.clutch, &f.propeller_shaft, &f.drivetrain);
    en.drag_kgfm = pct8(pct8(pct8(dt.engine_drag, fw.drag_pct), cl.drag_pct), ps.drag_pct);
    en.power_x10 = if flags & SetupFlags::OPPONENT != 0 {
        t.power_multiplier
    } else {
        u16::from(e.power_mult)
    }
    .wrapping_mul(10);
    en.upgrade_permille = mult as u16;
    en.turbo_low_rpm_power = Percent(i32::from(tk.low_rpm_power));
    en.turbo.gauge_max_x10 = tk.gauge_max;
    let sh = s.turbo;
    en.turbo.stages = [
        BoostStage {
            rpm: Rpm100(i32::from(sh[1])),
            boost_x10: sh[0],
            b_x10: sh[2],
            kind: 0,
        },
        BoostStage {
            rpm: Rpm100(i32::from(sh[4])),
            boost_x10: sh[3],
            b_x10: sh[5],
            kind: 0,
        },
    ];

    // Gearbox.
    let g = &mut sp.gearbox;
    for i in 0..8 {
        g.ratios[i] = Ratio1000(i32::from(s.gear_ratios[i]));
    }
    g.final_drive = Ratio1000(i32::from(s.final_drive));
    g.gear_count = f.gear.n_gears;
    g.clutch_inertia = pct8(pct8(dt.engine_inertia, fw.inertia_pct), cl.inertia_pct);
    g.clutch_release = Rpm10(i32::from(e.clutch_release));
    g.clutch_kind = cl.unread_0d;
    g.adjustable = f.gear.adjustable != 0 && flags & SetupFlags::RATIOS_HELD == 0;
    g.auto_level = s.auto_gear_level;

    // Drivetrain.
    let d = &mut sp.drivetrain;
    d.layout = dt.layout;
    d.awd_mode = dt.awd_mode;
    d.center_split = Percent(i32::from(dt.center_split));
    d.wheel_inertia = [
        pct8(
            pct8(pct8(dt.wheel_inertia_f, fw.wheel_pct), cl.wheel_f_pct),
            ps.front_pct,
        ),
        pct8(
            pct8(pct8(dt.wheel_inertia_r, fw.wheel_pct), cl.wheel_r_pct),
            ps.wheel_r_pct,
        ),
    ];
    d.drive_inertia = [
        pct8(dt.drive_inertia_f, ps.front_pct),
        pct8(dt.drive_inertia_r, ps.front_pct),
    ];

    // Differentials.
    let l = &mut sp.lsd;
    l.kind = [f.lsd.kind_f, f.lsd.kind_r];
    l.initial = [s.lsd_initial.front, s.lsd_initial.rear];
    l.accel = [s.lsd_accel.front, s.lsd_accel.rear];
    l.decel = [s.lsd_decel.front, s.lsd_decel.rear];

    // Brakes (the controller's steps interpolated).
    let bc = &f.brake_controller;
    sp.brakes = Brakes {
        torque: [f.brake.torque_f, f.brake.torque_r],
        handbrake: f.brake.handbrake,
        balance: [
            interp(bc.min_f, bc.max_f, bc.steps_f, s.brake_balance.front),
            interp(bc.min_r, bc.max_r, bc.steps_r, s.brake_balance.rear),
        ],
    };

    // Steering.
    let st = &f.steer;
    sp.steering = Steering {
        band_count: 6,
        speed_bands: [
            st.band_speed0,
            st.band_speed1,
            st.band_speed2,
            st.band_speed3,
            st.band_speed4,
            st.band_speed5,
        ],
        angle_bands: [
            st.band_angle0,
            st.band_angle1,
            st.band_angle2,
            st.band_angle3,
            st.band_angle4,
            st.band_angle5,
        ],
        angle_b: Degrees(i32::from(st.angle_b)),
        max_angle: Degrees(i32::from(st.max_angle)),
        angle_limit_x10: 9,
    };

    // Suspension (the settings' steps interpolated; the damper speed points and the unsprung mass constants).
    let su = &f.suspension;
    // bound front, rebound front, bound rear, rebound rear
    let dampers = fields::dampers(su);
    let stabs = fields::stabilizers(su);
    let springs = [s.spring.front, s.spring.rear];
    let cambers = [s.camber.front, s.camber.rear];
    let toes = [s.toe.front, s.toe.rear];
    let stab_steps = [s.stabilizer.front, s.stabilizer.rear];
    let scale = [s.damper_scale.front, s.damper_scale.rear];
    let bump_rubber = [su.bump_rubber_f, su.bump_rubber_r];
    let travel = [su.bump_f, su.bump_r, su.droop_f, su.droop_r];
    for a in 0..2 {
        let dmp = |k: usize, step_a: u8, step_b: u8| {
            let d = &dampers[k];
            Damper {
                low_speed: 30,
                low_force: interp(d.low.min, d.low.max, d.steps, step_a),
                high_speed: 70,
                high_force: interp(d.high.min, d.high.max, d.steps, step_b),
            }
        };
        let ds = &s.dampers[4 * a..4 * a + 4];
        sp.suspension[a] = AxleSuspension {
            spring: springs[a],
            stabilizer: interp(stabs[a].range.min, stabs[a].range.max, stabs[a].steps, stab_steps[a]),
            bump_rubber: bump_rubber[a],
            unsprung_mass_x4: 40,
            bound: dmp(2 * a, ds[0], ds[1]),
            rebound: dmp(2 * a + 1, ds[2], ds[3]),
            damper_speed_scale: scale[a],
            camber: Deg10(i32::from(cambers[a])),
            toe: toes[a],
            bump_travel: Mm(i32::from(travel[a])),
            droop_travel: Mm(i32::from(travel[2 + a])),
        };
    }

    // Tires.
    for a in 0..2 {
        sp.tires[a] = tire(&f.tire_size[a], &f.compound[a]);
    }
    let sg = &f.surface;
    for (i, v) in [sg.grip0, sg.grip1, sg.grip2, sg.grip3, sg.grip4, sg.grip5, sg.grip6]
        .into_iter()
        .enumerate()
    {
        sp.surface_grip[i] = Percent(i32::from(v));
    }

    // Assists.
    let (tc, asc) = (&f.tcs, &f.asc);
    sp.assists = Assists {
        tcs_level: interp(tc.min, tc.max, tc.steps, s.tcs),
        tcs_speed_term: tc.steer_relief,
        tcs_target: tc.gain,
        asc_term: asc.gain,
        asc_level: interp(asc.min, asc.max, asc.steps, s.asc),
    };

    // The write-back (`800770BC`).
    let mut wb = WriteBack {
        engine_sound: e.sound_set,
        muffler_sound: f.muffler.stage,
        flags,
    };
    if tk.gauge_max != 0 {
        wb.flags |= SetupFlags::TURBO;
        wb.muffler_sound = wb.muffler_sound.wrapping_add(4);
    }
    (sp, wb)
}
