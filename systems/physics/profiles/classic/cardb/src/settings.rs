//! GT2's 17 car settings: what each one reads
//! (`8005FBAC`), writes (`8005F8EC`) and goes back to (`80060320`), on a set-up and the rows fitted. The fitted
//! part's row decides whether a setting can be changed and how far.
//!
//! One change to GT2: the lowest TCS and ASC value is 1, not 0. At 0 the spec build's step table runs one below its
//! start and wraps to 255, the opposite of what the slider says.

use vehicle::{CarRowSet, PartRows, fields};

use super::build::{self, BuildError};
use super::fit::Fitter;
use super::gearbox::{GearFillTable, gear_fill_array};
use super::race_spec::RaceSpec;
use super::shop::kind_of;
use super::tune::{FrontRear, PartKind, Tune};

/// A setting, in GT2's mode order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Setting {
    Spring,
    RideHeight,
    /// The damper (below a stage 3 suspension: bound and rebound together).
    DamperBound,
    DamperRebound,
    Camber,
    Toe,
    Stabilizer,
    BrakeBalance,
    /// Each gear's ratio, then the final drive.
    Gears,
    /// The gearbox's auto setting (a top speed): it fills the ratios again.
    AutoGear,
    LsdInitial,
    LsdAccel,
    LsdDecel,
    YawControl,
    Asc,
    Tcs,
    Downforce,
}

impl Setting {
    pub const ALL: [Setting; 17] = [
        Setting::Spring,
        Setting::RideHeight,
        Setting::DamperBound,
        Setting::DamperRebound,
        Setting::Camber,
        Setting::Toe,
        Setting::Stabilizer,
        Setting::BrakeBalance,
        Setting::Gears,
        Setting::AutoGear,
        Setting::LsdInitial,
        Setting::LsdAccel,
        Setting::LsdDecel,
        Setting::YawControl,
        Setting::Asc,
        Setting::Tcs,
        Setting::Downforce,
    ];

    /// The set-up slot of the part that opens it.
    pub fn part(self) -> PartKind {
        use Setting::*;
        match self {
            Spring | RideHeight | DamperBound | DamperRebound | Camber | Toe | Stabilizer => PartKind::Suspension,
            BrakeBalance => PartKind::BrakeController,
            Gears | AutoGear => PartKind::Gear,
            LsdInitial | LsdAccel | LsdDecel | YawControl => PartKind::Lsd,
            Asc => PartKind::Asc,
            Tcs => PartKind::Tcs,
            Downforce => PartKind::RacingModify,
        }
    }
}

/// One value of a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Which value: 0 front, 1 rear; a gear's place from 0, then the final drive; 0 for a single one.
    pub at: u8,
    pub value: i32,
    pub min: i32,
    pub max: i32,
}

/// How much wider a car's graded parts open their settings, in hundredths of a percent of each range (not GT2's).
/// Half of it goes on each end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ranges {
    /// Springs, ride height and camber.
    pub suspension: i32,
    /// The gears and the final drive.
    pub gears: i32,
    pub lsd: i32,
    /// The brake controller's top end only: its lowest step is the weakest the brakes go.
    pub brake_balance: i32,
}

/// `row` opened by `by` hundredths of a percent of its span, at least one step and inside `least..=most`. A row that is
/// already past those bounds stays as it is on that side.
fn wider(mut row: Row, by: i32, least: i32, most: i32) -> Row {
    if by > 0 && row.min < row.max {
        let d = ((i64::from(row.max - row.min) * i64::from(by) + 10_000) / 20_000).max(1) as i32;
        row.min = (row.min - d).max(least).min(row.min);
        row.max = (row.max + d).min(most).max(row.max);
    }
    row
}

/// The rows a car's settings are read on.
#[derive(Clone, Copy)]
pub struct Rows<'a> {
    on: On<'a>,
    ranges: Ranges,
}

#[derive(Clone, Copy)]
enum On<'a> {
    /// A GT2 car: its set-up's parts are indices into GT2's tables.
    Gt2(Fitter<'a>),
    /// Another title's car on its own rows, its fitted parts already in them.
    Own(&'a CarRowSet, &'a GearFillTable),
}

impl<'a> Rows<'a> {
    /// A GT2 car's.
    pub fn gt2(f: Fitter<'a>) -> Rows<'a> {
        Rows { on: On::Gt2(f), ranges: Ranges::default() }
    }

    /// Another title's car's: its own rows, its fitted parts already in them.
    pub fn own(r: &'a CarRowSet, fill: &'a GearFillTable) -> Rows<'a> {
        Rows { on: On::Own(r, fill), ranges: Ranges::default() }
    }

    /// The same rows with the settings opened wider.
    pub fn with_ranges(self, ranges: Ranges) -> Rows<'a> {
        Rows { ranges, ..self }
    }

    /// The rows `t` has fitted: found in GT2's tables, or the car's own.
    pub fn fitted(&self, t: &Tune) -> Result<PartRows, BuildError> {
        match &self.on {
            On::Gt2(f) => build::fitted_rows(f.rows(), t),
            On::Own(r, _) => Ok(r.parts.clone()),
        }
    }

    /// The race spec of `t` on these rows.
    pub fn spec(&self, t: &Tune) -> Result<RaceSpec, BuildError> {
        Ok(build::race_spec_fitted(&self.fitted(t)?, t).0)
    }

    fn fill_table(&self) -> &'a GearFillTable {
        match &self.on {
            On::Gt2(f) => f.fill_table(),
            On::Own(_, t) => t,
        }
    }

    fn fill(&self, t: &Tune) -> Result<[Option<i32>; 8], BuildError> {
        let level = i32::from(t.settings.auto_gear_level) * 10;
        Ok(gear_fill_array(&self.spec(t)?, level, self.fill_table()))
    }

    /// The gear fill as the last refill left it: its final drive, auto level and (on a GT2 car) tires.
    fn fit_time_fill(&self, t: &Tune) -> Result<[Option<i32>; 8], BuildError> {
        let mut n = *t;
        n.settings.final_drive = t.write_back.fit_final_drive;
        n.settings.auto_gear_level = t.write_back.fit_auto_level;
        if let (On::Gt2(f), Some(tires)) = (&self.on, kind_of("tires")) {
            let stage = t.write_back.fit_tire_stage;
            for (slot, s) in [(PartKind::TiresFront, stage.front), (PartKind::TiresRear, stage.rear)] {
                if let Some(i) = u8::try_from(s).ok().and_then(|s| f.row_of(tires, slot, s)) {
                    n.parts.set(slot, i);
                }
            }
        }
        self.fill(&n)
    }

    /// `8005E84C`: the ratios filled from the auto level with the final drive and tires fitted, then the record of
    /// what they were filled for. The words past the gear count stay as they were.
    pub fn refill(&self, t: &mut Tune) -> Result<(), BuildError> {
        let ratios = self.fill(t)?;
        put_ratios(t, &ratios);
        let f = self.fitted(t)?;
        t.write_back.fit_auto_level = t.settings.auto_gear_level;
        t.write_back.fit_final_drive = t.settings.final_drive;
        t.write_back.fit_tire_stage = FrontRear::new(u16::from(f.tires_front.stage), u16::from(f.tires_rear.stage));
        Ok(())
    }

    /// The setting's values and ranges; empty when the fitted part does not open it.
    pub fn read(&self, t: &Tune, what: Setting) -> Result<Vec<Row>, BuildError> {
        let f = self.fitted(t)?;
        let mut rows = self.read_parts(t, &f, what)?;
        if self.ranges != Ranges::default() {
            let r = &self.ranges;
            for row in &mut rows {
                *row = match what {
                    // the least a spring or a ride height gets on any car's rows (`own`)
                    Setting::Spring => wider(*row, r.suspension, 17, 255),
                    Setting::RideHeight => wider(*row, r.suspension, 40, 255),
                    Setting::Camber => wider(*row, r.suspension, 0, 255),
                    Setting::LsdInitial | Setting::LsdAccel | Setting::LsdDecel => wider(*row, r.lsd, 0, 100),
                    Setting::BrakeBalance => {
                        let b = f.brake_controller;
                        let (lo, hi) = if row.at == 0 { (b.min_f, b.max_f) } else { (b.min_r, b.max_r) };
                        wider(*row, r.brake_balance, row.min, last_step(lo, hi, row.max))
                    }
                    _ => *row,
                };
            }
        }
        Ok(rows)
    }

    fn read_parts(&self, t: &Tune, f: &PartRows, what: Setting) -> Result<Vec<Row>, BuildError> {
        let s = &t.settings;
        let su = &f.suspension;
        let (dampers, stabs) = (fields::dampers(su), fields::stabilizers(su));
        // front and rear: the value, the least, the most
        let two = |v: FrontRear<u8>, front: [u8; 2], rear: [u8; 2], off: i32| {
            [(0, v.front, front), (1, v.rear, rear)]
                .map(|(at, v, [lo, hi])| Row {
                    at,
                    value: i32::from(v) - off,
                    min: i32::from(lo) - off,
                    max: i32::from(hi) - off,
                })
                .to_vec()
        };
        let one = |v: u8, lo: u8, hi: u8| {
            vec![Row {
                at: 0,
                value: i32::from(v),
                min: i32::from(lo),
                max: i32::from(hi),
            }]
        };
        let none = Vec::new();
        Ok(match what {
            Setting::Spring if su.stage >= 3 => two(
                s.spring,
                [su.spring_min_f, su.spring_max_f],
                [su.spring_min_r, su.spring_max_r],
                0,
            ),
            Setting::RideHeight if su.stage >= 2 => {
                two(s.ride_height, [su.ride_min_f, su.ride_max_f], [su.ride_min_r, su.ride_max_r], 0)
            }
            Setting::DamperBound if su.stage > 0 => two(
                FrontRear::new(s.dampers[0], s.dampers[4]),
                [1, dampers[0].steps],
                [1, dampers[2].steps],
                0,
            ),
            Setting::DamperRebound if su.stage == 3 => two(
                FrontRear::new(s.dampers[2], s.dampers[6]),
                [1, dampers[1].steps],
                [1, dampers[3].steps],
                0,
            ),
            Setting::Camber if su.stage > 0 => two(
                s.camber,
                [su.camber_min_f, su.camber_max_f],
                [su.camber_min_r, su.camber_max_r],
                0,
            ),
            Setting::Toe if su.stage >= 3 => {
                two(s.toe, [su.toe_min_f, su.toe_max_f], [su.toe_min_r, su.toe_max_r], 128)
            }
            Setting::Stabilizer if su.stage >= 3 => {
                two(s.stabilizer, [1, stabs[0].steps], [1, stabs[1].steps], 0)
            }
            Setting::BrakeBalance if f.brake_controller.stage > 0 => {
                let b = f.brake_controller;
                two(s.brake_balance, [1, b.steps_f], [1, b.steps_r], 0)
            }
            Setting::Gears if f.gear.stage >= 3 => self.gear_rows(t, f)?,
            Setting::AutoGear if f.gear.stage >= 3 => one(s.auto_gear_level, f.gear.auto_min, f.gear.auto_max),
            Setting::LsdInitial | Setting::LsdAccel | Setting::LsdDecel => {
                let l = f.lsd;
                let rows = match what {
                    Setting::LsdInitial => two(
                        s.lsd_initial,
                        [l.initial_min_f, l.initial_max_f],
                        [l.initial_min_r, l.initial_max_r],
                        0,
                    ),
                    Setting::LsdAccel => two(
                        s.lsd_accel,
                        [l.accel_min_f, l.accel_max_f],
                        [l.accel_min_r, l.accel_max_r],
                        0,
                    ),
                    _ => two(
                        s.lsd_decel,
                        [l.decel_min_f, l.decel_max_f],
                        [l.decel_min_r, l.decel_max_r],
                        0,
                    ),
                };
                rows.into_iter().filter(|r| r.min < r.max).collect()
            }
            Setting::YawControl if f.lsd.stage >= 5 => vec![Row {
                at: 1,
                value: i32::from(s.lsd_initial.rear),
                min: i32::from(f.lsd.initial_min_r),
                max: i32::from(f.lsd.initial_max_r),
            }],
            Setting::Asc if f.asc.stage > 0 => one(s.asc, f.asc.min.max(1), f.asc.max),
            Setting::Tcs if f.tcs.stage > 0 => one(s.tcs, f.tcs.min.max(1), f.tcs.max),
            Setting::Downforce if f.racing_modify.stage > 0 && f.racing_modify.cl_f_min < f.racing_modify.cl_f_max => {
                let r = f.racing_modify;
                two(s.downforce, [r.cl_f_min, r.cl_f_max], [r.cl_r_min, r.cl_r_max], 0)
            }
            _ => none,
        })
    }

    /// The gears and the final drive. A gear goes a third of the way to its neighbors in the fit-time fill
    /// (`80074D14`), and as far as its value when that is past it.
    fn gear_rows(&self, t: &Tune, f: &PartRows) -> Result<Vec<Row>, BuildError> {
        let s = &t.settings;
        let n = usize::from(f.gear.n_gears.clamp(1, 7));
        let fill = self.fit_time_fill(t)?;
        // a gear the fill gives nothing for stays where it is
        let at = |i: usize| fill[i].unwrap_or_else(|| i32::from(s.gear_ratios[i] as i16));
        let mut rows = Vec::with_capacity(n + 1);
        for i in 1..=n {
            let value = i32::from(s.gear_ratios[i] as i16);
            let lo = if i == n { 7 * at(n) / 8 } else { (2 * at(i) + at(i + 1)) / 3 };
            let hi = if i == 1 { 9 * at(1) / 8 } else { (at(i - 1) + 2 * at(i)) / 3 };
            // (opened before its value stretches it, or each step would open the next)
            let row = wider(Row { at: i as u8 - 1, value, min: lo, max: hi }, self.ranges.gears, 1, 32_767);
            rows.push(Row {
                min: row.min.min(value),
                max: row.max.max(value),
                ..row
            });
        }
        let last = Row {
            at: n as u8,
            value: i32::from(s.final_drive as i16),
            min: i32::from(f.gear.final_min as i16),
            max: i32::from(f.gear.final_max as i16),
        };
        rows.push(wider(last, self.ranges.gears, 1, 32_767));
        Ok(rows)
    }

    /// Sets value `at` of a setting (kept inside its range). False: the setting is not open, or has no such value.
    pub fn write(&self, t: &mut Tune, what: Setting, at: u8, value: i32) -> Result<bool, BuildError> {
        let Some(row) = self.read(t, what)?.into_iter().find(|r| r.at == at) else {
            return Ok(false);
        };
        let v = value.min(row.max).max(row.min);
        let rear = at == 1;
        let f = self.fitted(t)?;
        let s = &mut t.settings;
        let side = |p: &mut FrontRear<u8>, v: i32| *(if rear { &mut p.rear } else { &mut p.front }) = v as u8;
        let axle = if rear { 4 } else { 0 };
        match what {
            Setting::Spring => side(&mut s.spring, v),
            Setting::RideHeight => side(&mut s.ride_height, v),
            Setting::DamperBound => {
                s.dampers[axle] = v as u8;
                s.dampers[axle + 1] = v as u8;
                if f.suspension.stage != 3 {
                    s.dampers[axle + 2] = v as u8;
                    s.dampers[axle + 3] = v as u8;
                }
            }
            Setting::DamperRebound => {
                s.dampers[axle + 2] = v as u8;
                s.dampers[axle + 3] = v as u8;
            }
            Setting::Camber => side(&mut s.camber, v),
            Setting::Toe => side(&mut s.toe, v + 128),
            Setting::Stabilizer => side(&mut s.stabilizer, v),
            Setting::BrakeBalance => side(&mut s.brake_balance, v),
            Setting::Gears => match s.gear_ratios.get_mut(usize::from(at) + 1) {
                Some(r) if at < f.gear.n_gears.clamp(1, 7) => *r = v as u16,
                _ => s.final_drive = v as u16,
            },
            Setting::AutoGear => {
                s.auto_gear_level = v as u8;
                if f.gear.adjustable != 0 {
                    self.refill(t)?;
                }
            }
            Setting::LsdInitial | Setting::YawControl => side(&mut s.lsd_initial, v),
            Setting::LsdAccel => side(&mut s.lsd_accel, v),
            Setting::LsdDecel => side(&mut s.lsd_decel, v),
            Setting::Asc => s.asc = v as u8,
            Setting::Tcs => s.tcs = v as u8,
            Setting::Downforce => side(&mut s.downforce, v),
        }
        Ok(true)
    }

    /// The setting back at the fitted part's default (GT2's Start). False: the setting is not open.
    pub fn reset(&self, t: &mut Tune, what: Setting) -> Result<bool, BuildError> {
        if self.read(t, what)?.is_empty() {
            return Ok(false);
        }
        let f = self.fitted(t)?;
        let s = &mut t.settings;
        // the fitted suspension's own
        let mut d = *s;
        build::suspension_defaults(&mut d, &f.suspension);
        match what {
            Setting::Spring => s.spring = d.spring,
            Setting::RideHeight => s.ride_height = d.ride_height,
            Setting::DamperBound if f.suspension.stage != 3 => s.dampers = d.dampers,
            Setting::DamperBound => {
                for k in [0, 1, 4, 5] {
                    s.dampers[k] = d.dampers[k];
                }
            }
            Setting::DamperRebound => {
                for k in [2, 3, 6, 7] {
                    s.dampers[k] = d.dampers[k];
                }
            }
            Setting::Camber => s.camber = d.camber,
            Setting::Toe => s.toe = FrontRear::new(128, 128),
            Setting::Stabilizer => s.stabilizer = d.stabilizer,
            Setting::BrakeBalance => build::brake_controller_defaults(s, &f.brake_controller),
            Setting::Gears => {
                let level = s.auto_gear_level;
                build::gear_defaults(s, &f.gear);
                s.auto_gear_level = level;
                if f.gear.adjustable != 0 {
                    let fill = self.fit_time_fill(t)?;
                    put_ratios(t, &fill);
                }
            }
            Setting::AutoGear => s.auto_gear_level = f.gear.auto_level,
            Setting::LsdInitial | Setting::YawControl => {
                s.lsd_initial = FrontRear::new(f.lsd.initial_f, f.lsd.initial_r);
            }
            Setting::LsdAccel => s.lsd_accel = FrontRear::new(f.lsd.accel_f, f.lsd.accel_r),
            Setting::LsdDecel => s.lsd_decel = FrontRear::new(f.lsd.decel_f, f.lsd.decel_r),
            Setting::Asc => s.asc = f.asc.default,
            Setting::Tcs => s.tcs = f.tcs.default,
            Setting::Downforce => build::racing_modify_defaults(s, &f.racing_modify),
        }
        Ok(true)
    }

    /// The values of `from` put into `t` where `t`'s parts open the setting, kept inside its ranges. Returns the
    /// settings `from` had and `t` could not take as they were.
    pub fn take(&self, t: &mut Tune, from: &Tune, what: &[Setting]) -> Result<Vec<Setting>, BuildError> {
        let mut changed = Vec::new();
        // the same gearbox: its gears as they were set. Other parts (tires, a higher rev limit) move the gears'
        // ranges, not the gears, so they are not held to today's ranges
        let gears = [Setting::AutoGear, Setting::Gears];
        let copied = gears.iter().all(|s| what.contains(s))
            && t.parts.get(PartKind::Gear) == from.parts.get(PartKind::Gear)
            && !self.read(t, Setting::Gears)?.is_empty();
        if copied {
            let (s, f) = (&mut t.settings, &from.settings);
            (s.gear_ratios, s.final_drive, s.auto_gear_level) = (f.gear_ratios, f.final_drive, f.auto_gear_level);
            let (w, f) = (&mut t.write_back, &from.write_back);
            w.fit_auto_level = f.fit_auto_level;
            w.fit_final_drive = f.fit_final_drive;
            w.fit_tire_stage = f.fit_tire_stage;
        }
        // the auto setting fills the ratios, so it goes before them
        let first = what.iter().filter(|s| **s == Setting::AutoGear);
        for &w in first.chain(what.iter().filter(|s| **s != Setting::AutoGear)) {
            if copied && gears.contains(&w) {
                continue;
            }
            let now = self.read(t, w)?;
            let mut same = !now.is_empty();
            for r in now {
                let want = raw(from, w, r.at, usize::from(self.fitted(t)?.gear.n_gears));
                if w != Setting::AutoGear || want != r.value {
                    self.write(t, w, r.at, want)?;
                }
                let got = self.read(t, w)?.into_iter().find(|x| x.at == r.at);
                same &= got.is_some_and(|x| x.value == want);
            }
            if !same {
                changed.push(w);
            }
        }
        Ok(changed)
    }
}

/// Value `at` of a setting as `t` holds it, open or not (`gears`: the box's gear count).
fn raw(t: &Tune, what: Setting, at: u8, gears: usize) -> i32 {
    let s = &t.settings;
    let side = |p: FrontRear<u8>| i32::from(if at == 1 { p.rear } else { p.front });
    let axle = if at == 1 { 4 } else { 0 };
    match what {
        Setting::Spring => side(s.spring),
        Setting::RideHeight => side(s.ride_height),
        Setting::DamperBound => i32::from(s.dampers[axle]),
        Setting::DamperRebound => i32::from(s.dampers[axle + 2]),
        Setting::Camber => side(s.camber),
        Setting::Toe => side(s.toe) - 128,
        Setting::Stabilizer => side(s.stabilizer),
        Setting::BrakeBalance => side(s.brake_balance),
        Setting::Gears if usize::from(at) < gears.min(7) => i32::from(s.gear_ratios[usize::from(at) + 1]),
        Setting::Gears => i32::from(s.final_drive),
        Setting::AutoGear => i32::from(s.auto_gear_level),
        Setting::LsdInitial | Setting::YawControl => side(s.lsd_initial),
        Setting::LsdAccel => side(s.lsd_accel),
        Setting::LsdDecel => side(s.lsd_decel),
        Setting::Asc => i32::from(s.asc),
        Setting::Tcs => i32::from(s.tcs),
        Setting::Downforce => side(s.downforce),
    }
}

/// The last step of a `steps`-step setting from `lo` to `hi` whose value still fits its byte
/// ([`vehicle::fit::interp`]).
fn last_step(lo: u8, hi: u8, steps: i32) -> i32 {
    let (lo, hi) = (i32::from(lo), i32::from(hi));
    if hi <= lo || steps < 2 {
        return steps;
    }
    (1 + (255 - lo) * (steps - 1) / (hi - lo)).min(255)
}

fn put_ratios(t: &mut Tune, ratios: &[Option<i32>; 8]) {
    for (to, v) in t.settings.gear_ratios.iter_mut().zip(ratios) {
        if let Some(v) = v {
            // GT2 stores the low 16 bits
            *to = *v as u16;
        }
    }
}

#[cfg(test)]
mod tests;
