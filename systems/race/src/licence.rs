//! License tests in the tick (race kind 3): the line passes (stage G's license lap / split events, `8003D36C` /
//! `8003D2C0`) and the per-tick license check (`8003D5A4`, stage H after the clock), typed.
//!
//! The rules are pure functions on typed inputs ([`tick_check`], [`line_pass`]); [`licence_stage`] runs them on
//! the world for every car (GT2 checks every car; a license has one). The stop box needs each wheel's course
//! distance: the profile hands it in (the Classic profile projects the typed wheel points on the typed course, as
//! `8003D444` does).

use crate::components::{FinishState, LicenceStatus, Penalty, RaceState};
use crate::events::Event;
use crate::ids::CarIndex;
use crate::laps::LineEvent;
use crate::marks::{Branch, reach};
use crate::resources::{EventRules, RaceKind, ReplayMode, TickRate};
use crate::world::RaceWorld;
use classic_core::units::{ClockUnits, CourseDistanceQ, RaceTimeMs};

/// 1 km/h in the velocity norm's units (the rolling start writes speed = km/h x 1,138).
pub const KMH_NORM: i32 = 1138;

/// A test's time before it ends (car+0x788 reset value, 99:59:59.999 in ms).
pub const NO_TIME: RaceTimeMs = RaceTimeMs(0x1575_29FF);

/// The test kind (rules[2]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TestKind {
    /// 2: stop inside the box.
    StopInBox,
    /// 3: reach the point-to-point course's last sector line.
    FinishLine,
    /// 5: drive rules[1] laps.
    Laps,
    /// Any other value (events: 0). No line pass and no box test.
    Other(u8),
}

impl TestKind {
    pub const fn from_code(c: u8) -> TestKind {
        match c {
            2 => TestKind::StopInBox,
            3 => TestKind::FinishLine,
            5 => TestKind::Laps,
            c => TestKind::Other(c),
        }
    }
    pub const fn code(self) -> u8 {
        match self {
            TestKind::StopInBox => 2,
            TestKind::FinishLine => 3,
            TestKind::Laps => 5,
            TestKind::Other(c) => c,
        }
    }
}

/// The stop box along the course (rules[36] x 10 m to that + rules[37] m), course distance (1/65536 m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopBox {
    pub from: CourseDistanceQ,
    pub to: CourseDistanceQ,
}

impl StopBox {
    /// From the two rule bytes: the C's `(r36 x 10) << 16` and `(r36 x 10 + r37) << 16` (no overflow: <= 2,805 m).
    pub const fn from_rules(tens_of_m: u8, length_m: u8) -> StopBox {
        let lo = tens_of_m as i32 * 10;
        StopBox {
            from: CourseDistanceQ(lo << 16),
            to: CourseDistanceQ((lo + length_m as i32) << 16),
        }
    }
}

/// What the license code reads of the rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LicenceRules {
    pub kind: TestKind,
    /// rules[1]: the laps of a kind-5 test.
    pub laps: u8,
    pub stop_box: StopBox,
}

impl LicenceRules {
    pub fn of(rules: &EventRules) -> LicenceRules {
        LicenceRules {
            kind: TestKind::from_code(rules.test_kind),
            laps: rules.laps,
            stop_box: StopBox::from_rules(rules.stop_box[0], rules.stop_box[1]),
        }
    }
}

/// `8003C344`: the octagonal velocity norm, `max + (mid + min) / 4` of the absolute components (wrapping as the
/// C's s32 arithmetic).
pub fn speed_norm(v: [i32; 3]) -> i32 {
    let [mut a, mut b, mut c] = v.map(|x| x.wrapping_abs());
    if a < b {
        core::mem::swap(&mut a, &mut b);
    }
    if a < c {
        core::mem::swap(&mut a, &mut c);
    }
    a.wrapping_add(b.wrapping_add(c) >> 2)
}

/// One tick's inputs of the stop-box test, asked only when the test gets that far (the C reads them in that
/// order: the wheels' distances, then the speed, then the wheels' surfaces).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopSample {
    /// Each wheel point's course distance as `80028BF8` gives it (not yet wrapped).
    pub wheel_distance: [CourseDistanceQ; 4],
    /// The course length (the wrap: a value past 7/8 of it counts as before the line).
    pub course_length: CourseDistanceQ,
    /// The car's velocity components (car+0x654..+0x65C, the norm's units).
    pub velocity: [i32; 3],
    /// Wheels on a surface >= 2 (off the paved road).
    pub wheels_off_road: u8,
    /// The race clock after this tick's step.
    pub clock: ClockUnits,
    /// The car's last lap-line time (car+0x7AC: never moved in race kind 3, so 0).
    pub line_time: RaceTimeMs,
    pub rate: TickRate,
}

impl StopSample {
    /// `8003D444`: the smallest and largest wheel distance, a value past 7/8 of the course taken as negative.
    pub fn extent(&self) -> (i32, i32) {
        let l = self.course_length.0;
        let seven_eighths = (l / 8) * 7;
        let (mut lo, mut hi) = (i32::MAX, i32::MIN + 1);
        for d in self.wheel_distance {
            let mut v = d.0;
            if seven_eighths < v {
                v = v.wrapping_sub(l);
            }
            lo = lo.min(v);
            hi = hi.max(v);
        }
        (lo, hi)
    }
}

/// `8003D5A4`: one car's license check after the clock. A finished test is left alone; a penalty fails it (a
/// course cut first: result 4, then a hard hit: result 5); a stop test fails on a wheel past the box end (3),
/// waits while a wheel is short of the box or the car is at 1 km/h or more, fails when stopped with a wheel off
/// the road (4), and otherwise passes with the clock after the tick plus a tick's fraction for the speed left.
pub fn tick_check(
    status: LicenceStatus,
    penalty: Penalty,
    rules: &LicenceRules,
    sample: impl FnOnce() -> StopSample,
) -> LicenceStatus {
    if status != LicenceStatus::Running {
        reach(Branch::LicenceCheckDone);
        return status;
    }
    match penalty {
        Penalty::CourseCut => {
            reach(Branch::LicenceFailCut);
            return LicenceStatus::Failed(LicenceFail::OffCourse);
        }
        Penalty::HardHit => {
            reach(Branch::LicenceFailHit);
            return LicenceStatus::Failed(LicenceFail::Crash);
        }
        Penalty::None => {}
    }
    if rules.kind != TestKind::StopInBox {
        reach(Branch::LicenceCheckNotStop);
        return status;
    }
    let s = sample();
    let (lo, hi) = s.extent();
    if hi > rules.stop_box.to.0 {
        reach(Branch::LicenceOvershoot);
        return LicenceStatus::Failed(LicenceFail::Overshoot);
    }
    if lo < rules.stop_box.from.0 {
        reach(Branch::LicenceShortOfBox);
        return status;
    }
    let v = speed_norm(s.velocity);
    if v >= KMH_NORM {
        reach(Branch::LicenceBoxMoving);
        return status;
    }
    if s.wheels_off_road > 0 {
        reach(Branch::LicenceStoppedOffRoad);
        return LicenceStatus::Failed(LicenceFail::OffCourse);
    }
    reach(Branch::LicenceStopPass);
    LicenceStatus::Passed {
        time: stop_time(s.clock, v, s.rate, s.line_time),
    }
}

/// The stop test's time: `(u32)(clock + v x step / 1138) / 3 - line time` with step = 50 at 60 Hz, else 100.
pub fn stop_time(clock: ClockUnits, v: i32, rate: TickRate, line_time: RaceTimeMs) -> RaceTimeMs {
    // (WORLD-120: the world tick's clock step, `RaceClock::step`: 100 at 30 Hz, 50 at 60 Hz as GT2, 25 at 120 Hz)
    let step = crate::resources::RaceClock::step(rate) as i32;
    let bonus = v.wrapping_mul(step) / KMH_NORM;
    RaceTimeMs((clock.0.wrapping_add(bonus as u32) / 3).wrapping_sub(line_time.0))
}

/// `8003D36C` / `8003D2C0`: a license line event of stage G. A lap test passes at its last lap line (time = the
/// line time: lap 1 starts at GO), a point-to-point test at the course's last sector line (`sectors` = the
/// course's line count; time = the split, the line time since car+0x7AC = 0). Anything else is the HUD's split.
pub fn line_pass(status: LicenceStatus, rules: &LicenceRules, e: &LineEvent, sectors: usize) -> LicenceStatus {
    if status != LicenceStatus::Running {
        return status;
    }
    match *e {
        LineEvent::LicenceLap { lap, at } => {
            if rules.kind == TestKind::Laps && lap == rules.laps as i16 {
                reach(Branch::LicenceLapPass);
                return LicenceStatus::Passed { time: at };
            }
            reach(Branch::LicenceLapSplit);
            status
        }
        LineEvent::LicenceSplit { sector, time } => {
            if rules.kind == TestKind::FinishLine && sector as usize + 1 == sectors {
                reach(Branch::LicenceSectorPass);
                return LicenceStatus::Passed { time };
            }
            reach(Branch::LicenceSectorSplit);
            status
        }
        _ => status,
    }
}

/// A failed test's reason (the classic result codes 3, 4, 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LicenceFail {
    /// 3: a wheel past the stop box's end.
    Overshoot,
    /// 4: a course cut, or stopped in the box with a wheel off the road.
    OffCourse,
    /// 5: a hard hit ("Crash!").
    Crash,
}

impl LicenceStatus {
    /// The classic triple (car+0x77D state, car+0x782 result, car+0x788 time).
    pub const fn classic(self) -> (u8, u8, u32) {
        match self {
            LicenceStatus::Running => (0, 0, NO_TIME.0),
            LicenceStatus::Passed { time } => (1, 1, time.0),
            LicenceStatus::Failed(f) => (2, f.code(), NO_TIME.0),
        }
    }
    /// The result as the race's result block holds it (save+0xC50C; 0 while running).
    pub const fn result_code(self) -> u8 {
        self.classic().1
    }
    pub const fn ended(self) -> bool {
        !matches!(self, LicenceStatus::Running)
    }
}

impl LicenceFail {
    pub const fn code(self) -> u8 {
        match self {
            LicenceFail::Overshoot => 3,
            LicenceFail::OffCourse => 4,
            LicenceFail::Crash => 5,
        }
    }
    pub const fn from_code(c: u8) -> Option<LicenceFail> {
        match c {
            3 => Some(LicenceFail::Overshoot),
            4 => Some(LicenceFail::OffCourse),
            5 => Some(LicenceFail::Crash),
            _ => None,
        }
    }
}

/// Each wheel's course distance for the stop box (`8003D444`: the wheel points `(position + offset) << 4`
/// projected from the car's section hint): the profile's, called with the world.
pub type WheelDistances<'a, W> = dyn FnMut(&W, CarIndex) -> [CourseDistanceQ; 4] + 'a;

/// T13 (stage H, race kind 3), after the clock: this tick's license line events (stage G), then every car's
/// [`tick_check`]. A test that ends marks the car finished (car+0x728 = 1), writes the race's license result and
/// time (`800156EC`: save+0xC50C / +0xC510), and goes out as [`Event::LicenceCheck`]. The race state (5 after a
/// pass, 6 after a fail) is the race-state step's (T12, next tick), the finish sequence and jingle the frame's.
pub fn licence_stage<W: RaceWorld + ?Sized>(w: &mut W, wheels: &mut WheelDistances<'_, W>) {
    let (rules, sectors, lines, n) = {
        let f = w.flow();
        if f.setup.kind != RaceKind::Licence {
            return;
        }
        let rules = LicenceRules::of(f.rules);
        let sectors = f.timing.sector_lines.len();
        let lines: Vec<(CarIndex, LineEvent)> = f
            .events
            .this_tick()
            .iter()
            .filter_map(|e| match *e {
                Event::LicenceLine {
                    car,
                    lap,
                    sector: None,
                    time,
                } => Some((car, LineEvent::LicenceLap { lap, at: time })),
                Event::LicenceLine {
                    car,
                    sector: Some(s),
                    time,
                    ..
                } => Some((car, LineEvent::LicenceSplit { sector: s, time })),
                _ => None,
            })
            .collect();
        (rules, sectors, lines, f.cars)
    };
    for i in 0..n {
        let car = CarIndex(i as u16);
        let (before, penalty, clock, rate, length) = {
            let f = w.flow();
            (f.licence[i], f.laps[i].penalty, f.clock.units, f.rate, f.timing.length)
        };
        let mut st = before;
        for (c, e) in &lines {
            if *c == car {
                st = line_pass(st, &rules, e, sectors);
            }
        }
        let line_time = RaceTimeMs(0);
        st = tick_check(st, penalty, &rules, || {
            let (velocity, wheels_off_road) = w.stop_motion(i);
            StopSample {
                wheel_distance: wheels(w, car),
                course_length: length,
                velocity,
                wheels_off_road,
                clock,
                line_time,
                rate,
            }
        });
        if st != before {
            let f = w.flow();
            f.licence[i] = st;
            if st.ended() {
                f.laps[i].finish = FinishState::JustFinished;
                f.result.licence_result = st.result_code();
                f.result.licence_time = Some(RaceTimeMs(st.classic().2));
                f.events.push(Event::LicenceCheck {
                    car,
                    status: st.result_code(),
                });
                licence_end(w, car, st);
            }
        }
    }
}

/// A test's end as GT2 makes it (`8003D24C` pass / `8003D1F0` fail, then `800156EC`): the race state through
/// `8003692C` in the same tick (5 after a pass, 6 after a fail; the AI's line part with it: the profile's,
/// [`RaceWorld::licence_ended`]), the car's finish time word car+0x24 set to -1; a pass goes into the player's lap
/// table as lap 1 (the run's time and the lap's top speed, `8005E2D4`); outside a replay the finish sequence starts
/// (`8002A6A4`) and the finish jingle is cued (`80029C30`, as [`Event::FinishJingle`], which also starts the jingle
/// timer ctx+0x22 when it is 0). (the race state, car+0x24 and the jingle timer found
/// by the license drives in shadow.)
fn licence_end<W: RaceWorld + ?Sized>(w: &mut W, car: CarIndex, st: LicenceStatus) {
    let i = car.0 as usize;
    let new = if matches!(st, LicenceStatus::Passed { .. }) {
        RaceState::FinishStop
    } else {
        RaceState::Stop
    };
    w.licence_ended(car, new);
    let player = w.seat(i).player;
    let f = w.flow();
    f.laps[i].finish_time = Some(RaceTimeMs(u32::MAX));
    if let LicenceStatus::Passed { time } = st {
        let top = f.laps[i].lap_top_speed;
        if let Some(p) = player
            && let Some(t) = f.result.lap_tables.get_mut(p.0 as usize)
        {
            reach(Branch::LicencePassLapTable);
            t.record(1, time, top, false);
        }
    }
    if f.replay == ReplayMode::Live {
        reach(Branch::LicenceFinishSequence);
        f.finish.start();
        if f.hold.jingle_timer.0 == 0 {
            f.hold.jingle_timer = f.setup.fields_per_frame;
        }
        f.events.push(Event::FinishJingle);
    }
}

#[cfg(test)]
mod tests;
