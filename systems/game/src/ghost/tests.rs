use super::*;

const TIRES: [[f32; 3]; 2] = [[0.3, 0.2, 0.1]; 2];

fn key(modern: bool) -> GhostKey {
    GhostKey {
        course: "gt2-laguna".into(),
        car: "gt2-afc7n".into(),
        modern,
    }
}

/// A time trial as the ghost reads it: a car along x, the clock from the first line.
struct Drive {
    run: GhostRun,
    clock: u32,
    line: u32,
    x: f64,
    last: Option<(Option<u32>, [Option<u32>; 3])>,
    racing: bool,
}

impl Drive {
    fn new(run: GhostRun) -> Drive {
        Drive {
            run,
            clock: 0,
            line: 0,
            x: 0.0,
            last: None,
            racing: true,
        }
    }

    fn send(&mut self) {
        let frame = CarFrame {
            position: [self.x, 0.5, 0.0],
            ..CarFrame::default()
        };
        self.run.advance(&Tick {
            clock: self.clock,
            line: self.line,
            frame,
            tires: TIRES,
            racing: self.racing,
            finishing: false,
            last_lap: self.last,
        });
    }

    /// `n` ticks rolling to the first line at `speed` m/s (the clock stands at 0), then the tick that crosses it,
    /// `into` clock units past the line.
    fn roll_in(&mut self, n: usize, speed: f64, into: u32) {
        for _ in 0..n {
            self.x += speed / 30.0;
            self.send();
        }
        self.x += speed / 30.0;
        self.clock = into;
        self.send();
    }

    /// `n` ticks of a lap at `speed`.
    fn drive(&mut self, n: usize, speed: f64) {
        for _ in 0..n {
            self.x += speed / 30.0;
            self.clock += TICK_UNITS;
            self.send();
        }
    }

    /// The tick that crosses the line, `into` clock units past it; `valid`: the lap table times the lap.
    fn cross(&mut self, speed: f64, into: u32, valid: bool) -> u32 {
        self.x += speed / 30.0;
        self.clock += TICK_UNITS;
        let line = (self.clock - into) / 3;
        let ms = line - self.line;
        self.line = line;
        self.last = Some((valid.then_some(ms), [Some(ms / 3), Some(2 * ms / 3), None]));
        self.send();
        ms
    }
}

/// The rule's main line: the first lap is recorded from the line, it is the ghost on the next lap, in step with the
/// player's lap clock, and only a faster valid lap replaces it.
#[test]
fn the_best_lap_is_the_next_laps_ghost() {
    let mut d = Drive::new(GhostRun::new(key(false), GhostShow::BestLap, None));
    d.roll_in(10, 30.0, 40);
    assert_eq!(d.run.shot(), None, "no ghost before a lap is driven");
    // the car's place at lap time 0 of lap 1: 40 units before this tick, at 30 m/s
    let x0 = d.x - 30.0 * 40.0 / 3000.0;
    d.drive(300, 30.0);
    assert_eq!(d.run.shot(), None);
    let ms1 = d.cross(30.0, 70, true);
    assert_eq!(d.run.laps, vec![(ms1, true, true)]);
    let (k, g) = d.run.take_new().expect("the lap is a new ghost");
    assert_eq!((k, g.lap_ms), (key(false), ms1));
    assert_eq!(g.splits, [Some(ms1 / 3), Some(2 * ms1 / 3), None]);
    assert!(d.run.take_new().is_none());
    // the ghost starts with the lap: on the crossing tick it is where lap 1 was at the same lap time
    let at = |d: &Drive| x0 + 30.0 * (f64::from(d.clock) / 3.0 - f64::from(d.line)) / 1000.0;
    let s = d.run.shot().expect("the ghost shows from the tick its lap ends");
    assert!(s.cut, "it appeared: not blended");
    assert!(
        (s.car.pose.position[0] - at(&d)).abs() < 2e-3,
        "{} {}",
        s.car.pose.position[0],
        at(&d)
    );
    assert_eq!(s.car.look.tires[0].radius, f64::from(TIRES[0][0]));
    // a slower lap: the ghost goes at its own speed (this car does not come round: x is lap 1's), no more cuts
    for _ in 0..200 {
        d.drive(1, 20.0);
        let s = d.run.shot().unwrap();
        assert!(!s.cut);
        assert!((s.car.pose.position[0] - at(&d)).abs() < 2e-3);
    }
    // past the ghost's lap time: it has finished, not shown
    d.drive(200, 20.0);
    assert_eq!(d.run.shot(), None);
    let ms2 = d.cross(20.0, 10, true);
    assert!(ms2 > ms1);
    assert_eq!(d.run.laps.last(), Some(&(ms2, true, false)));
    assert!(d.run.take_new().is_none());
    assert_eq!(d.run.best().unwrap().lap_ms, ms1);
    assert!(d.run.shot().unwrap().cut, "the ghost's lap starts again: a cut");
    // a faster lap replaces it
    d.drive(250, 36.0);
    let ms3 = d.cross(36.0, 99, true);
    assert!(ms3 < ms1);
    assert_eq!(d.run.laps.last(), Some(&(ms3, true, true)));
    assert_eq!(d.run.best().unwrap().lap_ms, ms3);
    assert!(d.run.shot().unwrap().cut, "another lap's ghost: a cut");
}

/// An invalid lap (the lap table gives it no time) is never a ghost; the ghost shown stays.
#[test]
fn an_invalid_lap_is_no_ghost() {
    let mut d = Drive::new(GhostRun::new(key(false), GhostShow::BestLap, None));
    d.roll_in(3, 30.0, 0);
    d.drive(100, 30.0);
    let ms = d.cross(30.0, 50, false);
    assert_eq!(d.run.laps, vec![(ms, false, false)]);
    assert!(d.run.best().is_none() && d.run.shot().is_none());
    // the next lap is valid and slower than the invalid one: it is the ghost
    d.drive(150, 30.0);
    let ms2 = d.cross(30.0, 50, true);
    assert_eq!(d.run.best().unwrap().lap_ms, ms2);
    // an invalid faster lap leaves it
    d.drive(50, 30.0);
    d.cross(30.0, 50, false);
    assert_eq!(d.run.best().unwrap().lap_ms, ms2);
    assert!(d.run.shot().is_some());
}

/// A tick the clock did not move a tick's worth in breaks the lap (its poses are not the lap's).
#[test]
fn a_lap_with_a_missed_tick_is_no_ghost() {
    let mut d = Drive::new(GhostRun::new(key(false), GhostShow::BestLap, None));
    d.roll_in(3, 30.0, 0);
    d.drive(50, 30.0);
    d.clock += 500;
    d.drive(50, 30.0);
    let ms = d.cross(30.0, 50, true);
    assert_eq!(d.run.laps, vec![(ms, false, false)]);
    // the next lap is whole
    d.drive(50, 30.0);
    let ms = d.cross(30.0, 50, true);
    assert_eq!(d.run.best().unwrap().lap_ms, ms);
    // a lap whose time is not the lap table's newest (another lap's): no ghost
    d.drive(40, 30.0);
    d.x += 1.0;
    d.clock += TICK_UNITS;
    d.line = (d.clock - 50) / 3;
    d.last = Some((Some(7), [None; 3]));
    d.send();
    assert_eq!(d.run.best().unwrap().lap_ms, ms);
    assert_eq!(d.run.laps.last().map(|l| (l.1, l.2)), Some((false, false)));
}

/// Off: laps are still recorded (the ghost is there when the chip goes back to Best lap), none is shown.
#[test]
fn off_shows_nothing_and_still_records() {
    let mut d = Drive::new(GhostRun::new(key(false), GhostShow::Off, None));
    d.roll_in(3, 30.0, 20);
    d.drive(100, 30.0);
    d.cross(30.0, 50, true);
    d.drive(20, 30.0);
    assert!(d.run.best().is_some());
    assert_eq!(d.run.shot(), None);
    d.run.set_show(GhostShow::BestLap);
    d.drive(1, 30.0);
    assert!(d.run.shot().unwrap().cut);
}

/// A race that keeps no ghosts (not a time trial) records and shows nothing; past the race's finish the lap being
/// recorded is dropped and no ghost shows.
#[test]
fn no_key_and_not_racing() {
    let mut d = Drive::new(GhostRun::default());
    d.roll_in(3, 30.0, 20);
    d.drive(100, 30.0);
    d.cross(30.0, 50, true);
    assert!(d.run.best().is_none() && d.run.laps.is_empty());
    let mut d = Drive::new(GhostRun::new(key(true), GhostShow::BestLap, None));
    d.roll_in(3, 30.0, 20);
    d.drive(100, 30.0);
    d.cross(30.0, 50, true);
    d.drive(20, 30.0);
    assert!(d.run.shot().is_some());
    d.racing = false;
    d.drive(1, 30.0);
    assert_eq!(d.run.shot(), None);
    d.racing = true;
    d.drive(100, 30.0);
    d.cross(30.0, 50, true);
    assert_eq!(d.run.laps.len(), 1, "the lap that was being recorded is gone");
}

/// A ghost handed to a new race (the session's) shows from the first line; a standing start (the clock runs from
/// the first tick) records from there.
#[test]
fn a_kept_ghost_shows_from_the_first_line() {
    let mut a = Drive::new(GhostRun::new(key(false), GhostShow::BestLap, None));
    a.roll_in(3, 30.0, 20);
    a.drive(100, 30.0);
    a.cross(30.0, 50, true);
    let (_, g) = a.run.take_new().unwrap();
    let mut b = Drive::new(GhostRun::new(key(false), GhostShow::BestLap, Some(g.clone())));
    b.roll_in(5, 25.0, 60);
    let s = b.run.shot().expect("the ghost starts at the line with the player");
    assert!(s.cut);
    let want = g.track.at(0.02).unwrap().frame.position[0];
    assert!((s.car.pose.position[0] - want).abs() < 1e-9);
    assert!(b.run.take_new().is_none());
}

#[test]
fn the_store_keeps_the_fastest_and_trims_the_oldest() {
    let ghost = |ms: u32| {
        let mut track = Track::new(RATE, TIRES);
        for _ in 0..=(ms as usize * 30 / 1000 + 2) {
            track.push(&CarFrame::default());
        }
        Arc::new(Ghost {
            lap_ms: ms,
            splits: [None; 3],
            track,
        })
    };
    let mut s = Ghosts::default();
    assert_eq!(s.show, GhostShow::BestLap);
    assert!(s.keep(key(false), ghost(2000)));
    assert!(!s.keep(key(false), ghost(2000)));
    assert!(!s.keep(key(false), ghost(2500)));
    assert!(s.keep(key(false), ghost(1500)));
    // the other physics is another ghost: one model's ghost is never the other's
    assert!(s.get(&key(true)).is_none());
    assert!(s.keep(key(true), ghost(1000)));
    assert_eq!(s.get(&key(false)).unwrap().lap_ms, 1500);
    assert_eq!(s.len(), 2);
    // classic used last: modern goes first
    assert_eq!(s.take(&key(false)).unwrap().lap_ms, 1500);
    assert_eq!(s.by_use()[0].0, &key(false));
    s.trim(1);
    assert!(s.get(&key(true)).is_none() && s.get(&key(false)).is_some());
    s.trim(0);
    assert!(s.is_empty());
}

#[test]
fn the_chip_and_the_script_words() {
    assert_eq!(GhostShow::BestLap.label(), "Best lap");
    assert_eq!(GhostShow::Off.label(), "Off");
    assert_eq!(GhostShow::Off.next(), GhostShow::BestLap);
    assert_eq!(GhostShow::BestLap.next(), GhostShow::Off);
    assert_eq!(GhostShow::parse("off"), Some(GhostShow::Off));
    assert_eq!(GhostShow::parse("best"), Some(GhostShow::BestLap));
    assert_eq!(GhostShow::parse("on"), None);
}

/// GT2's distance rule: option 1 always see-through; 2 and 3 within 3 m and 5 m by the octagonal distance.
#[test]
fn gt2s_display_rule() {
    let eye = [10.0, 1.0, -4.0];
    let at = |d: [f64; 3]| [eye[0] + d[0], eye[1] + d[1], eye[2] + d[2]];
    assert!(GhostDisplay::Always.see_through(eye, at([500.0, 0.0, 0.0])));
    assert!(GhostDisplay::Near3.see_through(eye, at([2.99, 0.0, 0.0])));
    assert!(!GhostDisplay::Near3.see_through(eye, at([3.01, 0.0, 0.0])));
    assert!(GhostDisplay::Near5.see_through(eye, at([0.0, 0.0, -4.99])));
    assert!(!GhostDisplay::Near5.see_through(eye, at([0.0, 0.0, 5.01])));
    // the largest axis, half the middle, a quarter of the smallest: 2 + 1 + 0.25 m
    assert_eq!(octagonal([1.0, -2.0, 2.0]), 0x20000 + 0x10000 + 0x4000);
    assert!(!GhostDisplay::Near3.see_through(eye, at([2.0, 2.0, 1.0])));
}
