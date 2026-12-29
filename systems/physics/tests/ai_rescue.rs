//! The AI's cars put back on an imported course after 15 s without progress, on classic physics
//! ([`profile_classic::ai::recovery_fix::OwnAi`]): Arcade's race of six on a course of GT1, GT3
//! and GT4, a car held where it is after every tick, and what may and may not happen to it.
//!
//! `cargo test --release -p physics --test ai_rescue -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder holding the
//! `gt1` to `gt4` OVols (default `~/.cache/gt-legacy/ovol`). Read only.


use classic_core::units::{Classic, CourseDistanceQ, RaceTimeMs};
use ovol::io::Ovol;
use profile_classic::ai::recovery_fix::{FixCar, RESET_BACK_M, RESET_GAP_M, RESET_S, RESET_STEP_M, RESET_TRIES};
use race::components::RaceState;
use profile_classic::load::{self, ClassicData};
use profile_classic::session::{FrameRecord, Runner};
use profile_classic::world::World;
use physics::model::DriverInput;
use profile_classic_model::ClassicModel;

mod common;
use common::{installs, race_of_six, road};

const COURSES: [&str; 3] = ["gt1-autumn", "gt3-rome", "gt4-seoul"];
/// GT2's ticks a second.
const RATE: f64 = 30.0;

struct Race {
    w: World<Classic>,
    r: Runner,
    /// How often each car was put back: it stands elsewhere a tick later.
    back: [u32; 6],
}

impl Race {
    fn of(w: &World<Classic>) -> Race {
        Race { w: w.clone(), r: Runner::new(), back: [0; 6] }
    }

    /// The race of six on course `id` (GT2's own: its file's name), 3 laps.
    fn new(data: &ClassicData, gt2: &Ovol, id: &str) -> Race {
        let road = road(gt2, id).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(road.ai, "{id}");
        let w = race_of_six(data, &road, id, 3).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(w.car_count(), 6);
        Race::of(&w)
    }

    /// One of GT2's ticks; `held` stay where they are in `from`.
    fn tick(&mut self, held: Option<(&World<Classic>, &[usize])>) {
        let was = self.w.cars.body.clone();
        while !self.r.frame(&mut self.w, FrameRecord::default()).outcome.ticked {}
        for (i, n) in self.back.iter_mut().enumerate() {
            let (p, q) = (self.w.cars.body.rows[i].position, was.rows[i].position);
            let m = (f64::from(p.x.0 - q.x.0) / 4096.0).hypot(f64::from(p.y.0 - q.y.0) / 4096.0);
            *n += u32::from(m > 6.0);
        }
        let counted = self.w.race.own_ai.as_ref().map_or(0, |a| a.resets);
        assert_eq!(counted, u64::from(self.back.iter().sum::<u32>()), "each is counted");
        if let Some((from, cars)) = held {
            for &i in cars {
                self.w.cars.body.rows[i] = from.cars.body.rows[i];
                self.w.cars.progress.rows[i] = from.cars.progress.rows[i];
                self.w.cars.contacts.rows[i] = from.cars.contacts.rows[i];
            }
        }
    }

    /// `s` seconds.
    fn run(&mut self, s: f64, held: Option<(&World<Classic>, &[usize])>) {
        (0..(s * RATE) as u32).for_each(|_| self.tick(held));
    }

    /// The race 25 s after its start: the cars are spread out and driving.
    fn under_way(data: &ClassicData, gt2: &Ovol, id: &str) -> Race {
        let mut r = Race::new(data, gt2, id);
        while r.w.race.hold.holding() {
            r.tick(None);
        }
        r.run(25.0, None);
        assert_eq!(r.back, [0; 6], "{id}");
        r
    }

    fn apart(&self, a: usize, b: usize) -> f64 {
        let (p, q) = (self.w.cars.body.rows[a].position, self.w.cars.body.rows[b].position);
        (f64::from(p.x.0 - q.x.0) / 4096.0).hypot(f64::from(p.y.0 - q.y.0) / 4096.0)
    }

    fn at_m(&self, i: usize) -> f64 {
        f64::from(self.w.cars.progress.rows[i].distance.0) / 65536.0
    }
}

/// Held for 15 s, an opponent stands 15 m back on its line at rest, touches nobody, and drives on round the course; its lap
/// count stays.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn a_car_that_stands_is_put_back_and_drives_on() {
    let (gt2, data) = installs();
    for id in COURSES {
        let mut r = Race::under_way(&data, &gt2, id);
        let from = r.w.clone();
        let (lap, at) = (from.cars.laps.rows[3].lap, r.at_m(3));
        r.run(RESET_S - 1.0, Some((&from, &[3])));
        assert_eq!(r.back[3], 0, "{id}: not before its time");
        let mut s = RESET_S - 1.0;
        while r.back[3] == 0 {
            assert!(s < RESET_S + 10.0, "{id}: never put back");
            r.tick(None);
            if r.back[3] == 0 {
                r.w.cars.body.rows[3] = from.cars.body.rows[3];
                r.w.cars.progress.rows[3] = from.cars.progress.rows[3];
            }
            s += 1.0 / RATE;
        }
        let back = at - r.at_m(3);
        let most = f64::from(RESET_BACK_M + (RESET_TRIES - 1) * RESET_STEP_M) + 2.0;
        assert!((f64::from(RESET_BACK_M) - 2.0..most).contains(&back), "{id}: {back} m back");
        assert!(r.w.cars.body.rows[3].speed.0.abs() < 4096, "{id}: at rest");
        for o in (0..6).filter(|&o| o != 3) {
            assert!(r.apart(3, o) > RESET_GAP_M - 3.0, "{id}: {:.1} m from car {o}", r.apart(3, o));
        }
        let mut hit = false;
        for _ in 0..(2.0 * RATE) as u32 {
            r.tick(None);
            hit |= r.w.cars.contacts.rows[3].car || r.w.cars.contacts.rows[3].wall;
        }
        assert!(!hit, "{id}: no contact on the way");
        assert_eq!(r.w.cars.laps.rows[3].lap, lap, "{id}");
        r.run(20.0, None);
        assert!(r.at_m(3) > at + 100.0 || r.w.cars.laps.rows[3].lap > lap, "{id}: it drives on");
        println!("{id}: put back {back:.1} m after {s:.1} s, {} reset(s)", r.back[3]);
    }
}

/// Opponents only: the player's car may stand as long as it likes. On GT2's own course no car is put back.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn never_the_player_and_never_on_gt2_s_own_courses() {
    let (gt2, data) = installs();
    let mut r = Race::under_way(&data, &gt2, COURSES[0]);
    let from = r.w.clone();
    r.run(40.0, Some((&from, &[0])));
    assert_eq!(r.back[0], 0, "the player's");
    let mut r = Race::under_way(&data, &gt2, "autumn");
    assert!(r.w.race.own_ai.is_none());
    let from = r.w.clone();
    r.run(40.0, Some((&from, &[0, 1, 2, 3, 4, 5])));
    assert_eq!((r.back, r.w.race.own_ai.is_none()), ([0; 6], true), "GT2's own");
    assert!((r.at_m(3) - f64::from(from.cars.progress.rows[3].distance.0) / 65536.0).abs() < 0.01);
}

/// Not on the grid however long the start is held, and the clock starts when the hold ends.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn not_on_the_start_grid() {
    let (gt2, data) = installs();
    for id in COURSES {
        let mut r = Race::new(&data, &gt2, id);
        let hold = r.w.race.hold;
        let from = r.w.clone();
        for _ in 0..(40.0 * RATE) as u32 {
            r.w.race.hold = hold;
            r.tick(None);
        }
        assert_eq!(r.back[3], 0, "{id}: held");
        assert_eq!(r.w.cars.body.rows[3].position.x, from.cars.body.rows[3].position.x, "{id}");
        while r.w.race.hold.holding() {
            r.tick(None);
        }
        r.run(RESET_S - 1.0, Some((&from, &[3])));
        assert_eq!(r.back[3], 0, "{id}: the wait starts at the start");
    }
}

/// Not in a pit stop, whatever part of it, and not after the finish.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn not_in_the_pits_and_not_after_the_finish() {
    let (gt2, data) = installs();
    let r0 = Race::under_way(&data, &gt2, COURSES[2]);
    use RaceState::*;
    for state in [PitEntry, PitLane, PitExit, CoolDown, FinishStop, Stop, Parked] {
        let mut r = Race::of(&r0.w);
        let from = r.w.clone();
        for _ in 0..(40.0 * RATE) as u32 {
            r.w.cars.race_state.rows[3].state = state;
            r.tick(Some((&from, &[3])));
        }
        assert_eq!(r.back[3], 0, "{state:?}");
    }
    // the pit's timer alone (a car at its box)
    let mut r = Race::of(&r0.w);
    let from = r.w.clone();
    for _ in 0..(40.0 * RATE) as u32 {
        r.w.cars.race_state.rows[3].pit_timer = 60;
        r.tick(Some((&from, &[3])));
    }
    assert_eq!(r.back[3], 0, "at its box");
}

/// With `OwnAi::pits` a car that stands on its way into, through or out of the pits is put on the circuit and races on:
/// still with its stop to make, but for one on its way out. Not at its box, and not once it has finished.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn from_the_pits_back_onto_the_circuit() {
    let (gt2, data) = installs();
    let mut r0 = Race::under_way(&data, &gt2, COURSES[2]);
    r0.w.race.own_ai.as_mut().unwrap().pits = true;
    use RaceState::*;
    let from = r0.w.clone();
    // car 3 held in `state` for `s` seconds; the state and the request it has once it is put back
    let held = |state, s: f64, timer, finished: bool| {
        let mut r = Race::of(&r0.w);
        for _ in 0..(s * RATE) as u32 {
            let rs = &mut r.w.cars.race_state.rows[3];
            (rs.state, rs.pit_timer, rs.pit_request) = (state, timer, true);
            if finished {
                r.w.cars.laps.rows[3].finish_time = Some(RaceTimeMs(60_000));
            }
            r.tick(Some((&from, &[3])));
            if r.back[3] > 0 {
                let rs = &r.w.cars.race_state.rows[3];
                return Some((rs.state, rs.pit_request));
            }
        }
        None
    };
    for (state, asks) in [(PitEntry, true), (PitLane, true), (PitExit, false)] {
        assert_eq!(held(state, RESET_S - 1.0, 0, false), None, "{state:?}: not before its time");
        assert_eq!(held(state, RESET_S + 10.0, 0, false), Some((Racing, asks)), "{state:?}");
        assert_eq!(held(state, 40.0, 0, true), None, "{state:?}: it has finished");
    }
    assert_eq!(held(PitLane, 40.0, 60, false), None, "at its box");
}

/// With cars on every spot behind it the car waits; once they are gone it is put back, clear of everyone.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn never_into_another_car() {
    let (gt2, data) = installs();
    for id in COURSES {
        let mut r = Race::under_way(&data, &gt2, id);
        // where the car was 15, 30, 45, 60 and 75 m before: the others stand there
        let mut trail = vec![r.w.clone()];
        while r.at_m(3) - f64::from(trail[0].cars.progress.rows[3].distance.0) / 65536.0 < 110.0 {
            r.tick(None);
            trail.push(r.w.clone());
        }
        let mut from = r.w.clone();
        let at = r.at_m(3);
        for (k, o) in [0usize, 1, 2, 4, 5].into_iter().enumerate() {
            let back = f64::from(RESET_BACK_M + k as i32 * RESET_STEP_M);
            let was = |w: &World<Classic>| at - f64::from(w.cars.progress.rows[3].distance.0) / 65536.0;
            let near = trail.iter().min_by(|a, b| (was(a) - back).abs().total_cmp(&(was(b) - back).abs())).unwrap();
            from.cars.body.rows[o] = near.cars.body.rows[3];
            from.cars.progress.rows[o] = near.cars.progress.rows[3];
            from.cars.contacts.rows[o] = near.cars.contacts.rows[3];
        }
        r.run(RESET_S + 15.0, Some((&from, &[0, 1, 2, 3, 4, 5])));
        assert_eq!(r.back[3], 0, "{id}: every spot is taken");
        // the one 30 m behind goes
        let mut gone = from.clone();
        for c in [&mut gone, &mut r.w] {
            c.cars.body.rows[1].position.x.0 += 4096 * 400;
        }
        let mut n = 0;
        while r.back[3] == 0 {
            r.tick(Some((&gone, &[0, 1, 2, 4, 5])));
            if r.back[3] == 0 {
                r.w.cars.body.rows[3] = from.cars.body.rows[3];
                r.w.cars.progress.rows[3] = from.cars.progress.rows[3];
            }
            n += 1;
            assert!(n < 100, "{id}: the free spot is not taken");
        }
        let near = (0..6).filter(|&o| o != 3).map(|o| r.apart(3, o)).fold(f64::MAX, f64::min);
        assert!(near >= RESET_GAP_M - 0.5, "{id}: {near:.1} m from another car");
        println!("{id}: waited, then {:.1} m back, {near:.1} m clear", at - r.at_m(3));
    }
}

/// An opponent put back past its line's last node, where the line is not the course's last (`maxspeed`: kind 0 of five, all
/// others have their main line last): on a road of the course, not on the section the next line's bytes spell (65414 of 124).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn past_the_last_node_of_a_line_that_is_not_the_course_s_last() {
    let (gt2, data) = installs();
    let mut r0 = Race::under_way(&data, &gt2, "maxspeed");
    // (as on an imported course; modern has the same rule on GT2's)
    r0.w.race.own_ai = Some(Default::default());
    let line = r0.w.race.ai_lines.lines[0].clone().expect("its main line");
    let sections = r0.w.race.course.as_ref().expect("the course").sections.len();
    assert!(usize::from(line.nodes[line.count].section as u16) >= sections, "what stands after the last node is no section");
    let (last, length) = (line.nodes[line.count - 1].distance.0, r0.w.race.timing.length.0);
    for k in 1..10 {
        let mut r = Race::of(&r0.w);
        let d = CourseDistanceQ(last + (length - last) / 10 * k);
        r.w.cars.progress.rows[3].distance = d;
        let a = r.w.race.own_ai.as_mut().unwrap();
        a.cars.resize(6, Default::default());
        a.cars[3].0 = FixCar { mark: Some(CourseDistanceQ(d.0 + 1)), stuck_s: 1000.0, ..Default::default() };
        r.tick(None);
        assert_eq!(r.back[3], 1, "{k}");
        assert!(usize::from(r.w.cars.ground.rows[3].section_hint as u16) < sections, "{k}");
        let by = f64::from(d.0) / 65536.0 - r.at_m(3);
        assert!((10.0..80.0).contains(&by), "{k}: {by} m behind");
    }
}

/// GT2's developer courses whose line has no node: the course loads, nobody has a line, and the player's car drives.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_OVOL_ROOT)"]
fn a_course_with_an_empty_line_loads_and_drives() {
    let (gt2, data) = installs();
    for id in ["l_20", "test_20a", "test_30a", "test_40a", "test_hs2", "test_l1"] {
        let course = load::read_course(&gt2, id).map_err(|e| e.0).unwrap();
        assert!(!course.has_racing_line() && course.ai_lines.iter().flatten().any(|l| l.is_empty()), "{id}");
        let mut r = Race::new(&data, &gt2, id);
        assert!(r.w.race.ai_lines.lines.iter().all(|l| l.is_none()), "{id}");
        let go = ClassicModel::pad_record(&DriverInput { throttle: 1.0, ..Default::default() }, false);
        while r.w.race.hold.holding() {
            r.tick(None);
        }
        // (the other five stand in its way soon)
        let mut fastest = 0;
        for _ in 0..(5.0 * RATE) as u32 {
            r.r.frame(&mut r.w, go);
            fastest = fastest.max(r.w.cars.body.rows[0].speed.0);
        }
        assert!(fastest > 5 * 4096, "{id}: {} m/s", fastest / 4096);
    }
}
