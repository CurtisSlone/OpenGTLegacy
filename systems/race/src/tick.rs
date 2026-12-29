//! The race flow's tick stages on a world: the lap's top speed (T11 sub-step), stage G
//! progress and lap lines with the lap record and the board gaps (T12), the clock (T13) and the running order
//! (T15). Each borrows the race flow's state of the world ([`RaceWorld::flow`]) and asks the profile for what it
//! reads of a car.

use crate::boards::Gap;
use crate::components::{FinishState, LapProgress, Penalty, RaceState};
use crate::events::Event;
use crate::finish::finish_car;
use crate::ids::CarIndex;
use crate::laps::{LineContext, LineEvent, WrongWayInputs, lap_lines, wrong_way};
use crate::marks::{Branch, reach};
use crate::resources::{RaceKind, ReplayMode};
use crate::results::points_for;
use crate::world::{Flow, RaceWorld, Seat};
use classic_core::units::{Classic, CourseDistanceQ, Mph100, RaceTimeMs};

/// Where a car is along the course (GT2 `course_track_distance`, the course system's code): the profile's locator,
/// called with the world for each car in the running order.
pub type Locate<'a, W> = dyn FnMut(&W, CarIndex) -> CourseDistanceQ + 'a;

/// T11 sub-step: the lap's top speed is the highest speedometer reading since the lap line (GT2 writes it in stage
/// F every tick, `80030488`).
pub fn top_speed_stage(laps: &mut [LapProgress], speedometers: impl IntoIterator<Item = Mph100>) {
    for (p, s) in laps.iter_mut().zip(speedometers) {
        if s.0 > p.lap_top_speed.0 {
            p.lap_top_speed = s;
        }
    }
}

/// T12 (stage G, `8003CF40`): per car in the running order the new course distance, the lap and sector lines, the
/// wrong-way flag and the lap record; then the boards' gaps. The race state's finish is the `Ai` system's part
/// of the stage ([`finish_car`]); its pit step is outside the slice.
/// The race flow's fold of this tick's physics events (T12's start, before the lap lines): the course cut's counter
/// (`OffCourse`) and the lap's penalty (`PenaltyRaised`: the first of the tick, and only while the lap has none;
/// GT2 writes car+0x727 / +0x726 inside the collision and probe steps, which the lap lines read after them).
pub fn fold_penalties(laps: &mut [LapProgress], events: &[Event<Classic>]) {
    for e in events {
        match *e {
            Event::OffCourse { car, ticks } => {
                reach(Branch::FoldOffCourse);
                laps[car.0 as usize].off_course_ticks = ticks;
            }
            Event::PenaltyRaised { car, cause } => {
                let l = &mut laps[car.0 as usize];
                if l.penalty == Penalty::None {
                    reach(Branch::FoldPenalty);
                    l.penalty = cause;
                } else {
                    reach(Branch::FoldPenaltyKept);
                }
            }
            _ => {}
        }
    }
}

/// T12 in the race hold (`8003CDE8` before its hold test, ctx+0x20): every car's course distance from its position
/// and section hint, nothing else (the lap lines, wrong way and race state are past the test). The distance the grid
/// placement left (`80032AB8`: located at the ground height, not the body's) is replaced on the hold's first tick.
pub fn hold_distance_stage<W: RaceWorld + ?Sized>(w: &mut W, locate: &mut Locate<'_, W>) {
    for &car in w.flow().order.order.clone().iter() {
        let d = locate(w, car);
        w.flow().progress[car.0 as usize].distance = d;
    }
}

pub fn progress_stage<W: RaceWorld + ?Sized>(w: &mut W, locate: &mut Locate<'_, W>) {
    {
        let f = w.flow();
        fold_penalties(f.laps, f.events.this_tick());
    }
    let (kind, replay, timing, order) = {
        let f = w.flow();
        (
            f.setup.kind,
            f.replay != ReplayMode::Live,
            f.timing.clone(),
            f.order.order.clone(),
        )
    };
    let n = w.flow().cars;
    let seats: Vec<Seat> = (0..n).map(|i| w.seat(i)).collect();
    // (the time trial's lap ring, at car 0's lines and after each car's, is not taken over at G2: it copies GT2's
    // motion images; see the Classic profile's `streams`)
    let mut line_events = Vec::new();
    for &car in order.iter() {
        let i = car.0 as usize;
        let d1 = locate(w, car);
        let m = w.motion(i);
        let mut f = w.flow();
        // (WORLD-120: the line fraction of the world tick that runs now: the world's rate, 30 Hz in classic)
        let cx = LineContext {
            course: &timing,
            clock: *f.clock,
            rate: f.rate,
            kind,
        };
        let d0 = f.progress[i].distance;
        f.progress[i].distance = d1;
        line_events.clear();
        let motion = lap_lines(&mut f.laps[i], d0, d1, m.speedometer, &cx, &mut line_events);
        let ww = WrongWayInputs {
            speed: m.speed,
            lateral_speed: m.lateral_speed,
            contact: m.contact,
            ai_controlled: seats[i].ai_controlled,
            racing: f.race_state[i].state == RaceState::Racing,
        };
        wrong_way(&mut f.laps[i], &mut f.hud_message[i], motion, &ww);
        for e in line_events.iter().copied() {
            match e {
                LineEvent::Board { lap, sector, at } => {
                    f.boards.boards[sector as usize].insert(lap, at, car);
                    f.events.push(Event::BoardInsert { car, lap, sector, at });
                }
                LineEvent::Lap {
                    lap,
                    at,
                    time,
                    top_speed,
                    penalty,
                } => {
                    lap_record(&mut f, &seats, car, lap, at, time, Mph100(top_speed.0), penalty, replay);
                }
                LineEvent::Split { sector, time, penalty } => {
                    let penalized = penalty != Penalty::None;
                    if let (Some(p), false) = (seats[i].player, replay) {
                        f.result.lap_tables[p.0 as usize].split(sector, time);
                    }
                    if kind == RaceKind::TimeTrial {
                        reach(Branch::SplitTimeTrial);
                        // the reference is the session record's split of this sector (none while the record has
                        // no time: 8001374C)
                        // (a world without the record, the game's own races: the best lap as before)
                        let reference = match *f.session_record {
                            Some(r) => r.time.and(r.splits.get(sector as usize).copied().flatten()),
                            None => *f.session_best_lap,
                        };
                        f.events.push(Event::LapReference {
                            car,
                            reference,
                            shown: Some(time),
                        });
                    }
                    f.events.push(Event::SectorCrossed {
                        car,
                        sector,
                        time,
                        penalized,
                    });
                }
                LineEvent::LicenceLap { lap, at } => {
                    f.events.push(Event::LicenceLine {
                        car,
                        lap,
                        sector: None,
                        time: at,
                    });
                    // 8003D36C: a lap line that is not a lap test's last goes to the HUD's split (80015510) as
                    // split lap x (lines + 1) - 1 (found by the S-1 demonstration)
                    let n = f.timing.sector_lines.len() as i32;
                    if !(f.rules.test_kind == 5 && lap == f.rules.laps as i16) {
                        reach(Branch::LicenceHudSplit);
                        let index = (lap as i32 * (n + 1) - 1) as u8;
                        licence_hud_split(&mut f, seats[i], car, index, at, replay);
                    }
                }
                LineEvent::LicenceSplit { sector, time } => {
                    let lap = f.laps[i].lap;
                    f.events.push(Event::LicenceLine {
                        car,
                        lap,
                        sector: Some(sector),
                        time,
                    });
                    // 8003D2C0: a sector line that is not a finish-line test's last goes to the HUD's split as split
                    // (lap - 1) x (lines + 1) + sector
                    let n = f.timing.sector_lines.len() as i32;
                    if !(f.rules.test_kind == 3 && sector as i32 == n - 1) {
                        reach(Branch::LicenceHudSplit);
                        let index = ((lap as i32 - 1) * (n + 1) + sector as i32) as u8;
                        licence_hud_split(&mut f, seats[i], car, index, time, replay);
                    }
                }
                LineEvent::PointToPointFinish => {
                    finish_car(&mut f.laps[i], &mut f.race_state[i], true, kind);
                }
            }
        }
    }
    let f = w.flow();
    let mut gaps: Vec<Gap> = Vec::new();
    f.boards.gaps(f.timing.sector_lines.len(), &mut gaps);
    for g in gaps {
        f.events.push(Event::BoardGap {
            car: g.car,
            board: g.board,
            gap: g.gap,
        });
    }
}

/// `80015510` -> `8001374C` for a license line that does not end the test: the car's penalty flag, the player's
/// lap table split (outside a replay) and the split banner, as a sector line's (index as GT2 computes it).
fn licence_hud_split(f: &mut Flow<'_>, seat: Seat, car: CarIndex, index: u8, time: RaceTimeMs, replay: bool) {
    let i = car.0 as usize;
    let penalized = f.laps[i].penalty != Penalty::None;
    if let (Some(p), false) = (seat.player, replay) {
        f.result.lap_tables[p.0 as usize].split(index, time);
    }
    f.events.push(Event::SectorCrossed {
        car,
        sector: index,
        time,
        penalized,
    });
}

/// `8001555C` -> `80013824`: the lap limit and the finish, the player's lap table, the result and points at the
/// player's finish, the finish sequence and jingle; the HUD banner goes out as [`Event::LapCrossed`].
#[allow(clippy::too_many_arguments)]
fn lap_record(
    x: &mut Flow<'_>,
    seats: &[Seat],
    car: CarIndex,
    lap: i16,
    at: RaceTimeMs,
    time: RaceTimeMs,
    top: Mph100,
    penalty: Penalty,
    replay: bool,
) {
    let i = car.0 as usize;
    let kind = x.setup.kind;
    let penalized = penalty != Penalty::None;
    let p2p = x.timing.point_to_point;
    let mut finished = if !kind.has_lap_limit() {
        if lap >= 999 {
            reach(Branch::LapNoLimitAt999);
            x.events.push(Event::LapCrossed {
                car,
                lap,
                at,
                time,
                penalized,
                counted: false,
            });
            return;
        }
        if p2p {
            reach(Branch::LapNoLimitPointToPoint);
        } else {
            reach(Branch::LapNoLimitKinds);
        }
        p2p
    } else {
        let limit = x.setup.lap_limit() as i16;
        if limit < lap {
            reach(Branch::LapOverLimitIgnored);
            x.events.push(Event::LapCrossed {
                car,
                lap,
                at,
                time,
                penalized,
                counted: false,
            });
            return;
        }
        let by_time = x.clock.past_time_limit(x.time_limit);
        let f = lap == limit || by_time;
        if f {
            reach(if lap == limit {
                Branch::LapFinishAtLimit
            } else {
                Branch::LapFinishTimeLimit
            });
            finish_car(&mut x.laps[i], &mut x.race_state[i], p2p, kind);
            x.laps[i].finish_time = Some(at);
            x.events.push(Event::Finished { car, time: at });
        }
        f
    };
    if let Some(player) = seats[i].player {
        if player.0 > 0 {
            reach(Branch::LapTableSecondPlayer);
        }
        if !replay {
            let table = &mut x.result.lap_tables[player.0 as usize];
            table.record(lap, time, top, penalized);
            if kind == RaceKind::TimeTrial {
                reach(Branch::LapTimeTrialReference);
                x.events.push(Event::LapReference {
                    car,
                    reference: *x.session_best_lap,
                    shown: Some(time),
                });
                // a lap without a penalty under the session record (none: -1) becomes the record: the lap table's
                // last entry, the "new record" flag (80013824, kind 6)
                if !penalized && x.session_best_lap.is_none_or(|b| time.0 < b.0) {
                    if let (Some(e), Some(_)) = (table.entries.last(), *x.session_record) {
                        *x.session_record = Some(*e);
                        *x.session_best_lap = e.time;
                        *x.new_record = 1;
                    }
                }
            }
            if finished {
                reach(Branch::ResultTaken);
                let place = x.order.place(car);
                table.place = Some(place);
                table.total = Some(at);
                if player.0 == 0 {
                    x.result.place = Some(place);
                    x.result.total = Some(at);
                }
            }
            // split screen: the race is over with its last player (GT2's battle with the first)
            finished = finished && all_finished(x, seats, car);
            if finished {
                reach(Branch::FinishSequenceStarts);
                x.finish.start();
                if kind.gives_points() {
                    reach(Branch::PointsGiven);
                    let table = x.rules.points.clone();
                    let n = x.cars;
                    x.result.points = (0..n)
                        .map(|j| points_for(x.order.place(CarIndex(j as u16)), &table))
                        .collect();
                    for (t, p) in x.result.series_totals.iter_mut().zip(&x.result.points) {
                        *t = t.wrapping_add(*p);
                    }
                }
                let place = x.order.place(car);
                x.events.push(Event::PlayerFinished { car, place, total: at });
            }
        } else {
            reach(Branch::LapReplayReference);
            x.events.push(Event::LapReference {
                car,
                reference: *x.session_best_lap,
                shown: None,
            });
        }
        if finished && x.hold.jingle_timer.0 == 0 {
            reach(Branch::FinishJingleStarts);
            x.hold.jingle_timer = x.setup.fields_per_frame;
            x.events.push(Event::FinishJingle);
        }
    }
    x.events.push(Event::LapCrossed {
        car,
        lap,
        at,
        time,
        penalized,
        counted: true,
    });
}

/// Every player but `car`, who just did, has finished.
fn all_finished(x: &Flow<'_>, seats: &[Seat], car: CarIndex) -> bool {
    let cars = seats.iter().zip(x.laps.iter()).enumerate();
    cars.take(usize::from(x.players))
        .filter(|(k, (s, _))| *k != usize::from(car.0) && s.player.is_some())
        .all(|(_, (_, l))| l.finish != FinishState::Racing)
}

/// T13 (stage H): the clock.
pub fn clock_stage(f: &mut Flow<'_>) {
    if crate::rolling::clock_waits(f.rolling.as_deref(), f.laps) {
        return;
    }
    let car0_lap = f.laps.first().map_or(0, |p| p.lap);
    // (WORLD-120: 3000 / the world's rate units a world tick: 100 in classic, 25 at 120 Hz)
    f.clock.tick(f.hold, f.setup.kind, car0_lap, f.rate);
}

/// T15 (stage J): the running order.
pub fn rank_stage(f: &mut Flow<'_>) {
    f.order.sort(f.laps, f.progress);
}

/// Whether a car has finished (for observers).
pub fn finished(laps: &[LapProgress], car: CarIndex) -> bool {
    laps[car.0 as usize].finish != FinishState::Racing
}
