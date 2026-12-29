use super::*;
use race::ids::CarIndex;
use crate::ids::CourseKey;
use race::resources::{EventRules, RaceKind, TickRate};
use crate::resources::{RaceSetup, SetupOrigin, TwoPlayerOptions};
use classic_core::units::{CourseDistanceQ, Fields};

/// Locates car k at 1000 + k; only the course distance is needed in the hold.
struct Hooks;
impl CourseLocator for Hooks {
    fn course_distance(&mut self, _w: &World<Classic>, car: CarIndex) -> CourseDistanceQ {
        CourseDistanceQ(1000 + car.0 as i32)
    }
}
impl PadControls for Hooks {
    fn pad_controls(&mut self, _car: CarIndex, _w: &mut World<Classic>) {}
}
impl TickHooks for Hooks {
    fn untyped(&mut self, _s: TickStage, _w: &mut World<Classic>) {}
}

/// START-DIST (rec-1102, free races on a sloped grid): GT2's 8003CDE8 writes the course distance before its
/// hold test, so the hold's first tick replaces the distance the grid placement 80032AB8 left (located at the
/// ground height, not the body's: 0x1E4 apart on Grand Valley's grid). The hold keeps only that write.
#[test]
fn the_race_hold_still_writes_the_course_distance() {
    let setup = RaceSetup {
        kind: RaceKind::from_code(2).unwrap(),
        course: CourseKey::default(),
        laps: 2,
        standing_start: true,
        tick_rate: TickRate::CLASSIC,
        fields_per_frame: Fields(2),
        entries: Vec::new(),
        event: None,
        board_seed: 0,
        handicap: 0,
        two_player: TwoPlayerOptions::default(),
        origin: SetupOrigin::default(),
    };
    let mut w = World::<Classic>::new(setup, EventRules::default());
    for _ in 0..2 {
        w.cars.progress.rows.push(Default::default());
        w.cars.laps.rows.push(Default::default());
    }
    w.race.order.order = vec![CarIndex(1), CarIndex(0)];
    w.race.hold.fields_left = Fields(10);
    let spec = crate::schedule::CLASSIC_TICK
        .iter()
        .find(|s| s.stage == TickStage::T12Progress)
        .unwrap();
    let mut hooks = Hooks;
    let mut check = WriteCheck::default();
    let mut t = ClassicTick {
        world: &mut w,
        hooks: &mut hooks,
        check: Some(&mut check),
    };
    assert!(t.gates_open(spec), "stage G runs in the hold");
    t.run(spec);
    let d: Vec<i32> = w.cars.progress.rows.iter().map(|p| p.distance.0).collect();
    assert_eq!(d, [1000, 1001]);
    assert_eq!(
        w.cars.laps.rows,
        vec![Default::default(); 2],
        "no lap lines in the hold"
    );
    assert!(check.violations.is_empty(), "{:?}", check.violations);
}
