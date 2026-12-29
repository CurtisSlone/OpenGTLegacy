//! The penalty fold ("Hit
//! timer, impact clamp, hit penalty"). The 05357 race (kind 2) takes no penalty: these pin the rules, and
//! gt2-fixtures' `penalties` test checks the course cut against the reference set's `cut_*` RAM logs.
//! (The fold is the race crate's, `race::tick::fold_penalties`; the probe's half is this profile's.)
use crate::physics::classic::probe::{CutCheck, CutRule, probe_results};
use classic_core::units::Classic;
use race::components::{LapProgress, Penalty};
use race::events::Event;
use race::hud;
use race::ids::CarIndex;
use race::resources::RaceKind;
use race::tick::fold_penalties;

fn laps(n: usize) -> Vec<LapProgress> {
    vec![LapProgress::default(); n]
}

#[test]
fn the_first_penalty_flags_the_lap_and_the_counter_follows() {
    let mut l = laps(2);
    let ev: Vec<Event<Classic>> = vec![
        Event::OffCourse {
            car: CarIndex(1),
            ticks: 1,
        },
        Event::PenaltyRaised {
            car: CarIndex(1),
            cause: Penalty::CourseCut,
        },
        Event::PenaltyRaised {
            car: CarIndex(1),
            cause: Penalty::HardHit,
        },
    ];
    fold_penalties(&mut l, &ev);
    assert_eq!((l[1].penalty, l[1].off_course_ticks), (Penalty::CourseCut, 1));
    assert_eq!(l[0], LapProgress::default());
    // a lap that has a penalty keeps it
    fold_penalties(
        &mut l,
        &[Event::PenaltyRaised {
            car: CarIndex(1),
            cause: Penalty::HardHit,
        }],
    );
    assert_eq!(l[1].penalty, Penalty::CourseCut);
}

#[test]
fn the_hud_shows_the_penalty_banner() {
    let mut h = vec![race::components::HudCar::default(); 1];
    hud::fold::<Classic>(
        &mut h,
        RaceKind::from_code(3).unwrap(),
        &Event::PenaltyRaised {
            car: CarIndex(0),
            cause: Penalty::HardHit,
        },
    );
    assert_eq!((h[0].penalty_timer, h[0].penalty_kind), (120, 1));
    hud::fold::<Classic>(
        &mut h,
        RaceKind::from_code(3).unwrap(),
        &Event::PenaltyRaised {
            car: CarIndex(0),
            cause: Penalty::CourseCut,
        },
    );
    assert_eq!((h[0].penalty_timer, h[0].penalty_kind), (120, 2));
}

fn rule(applies: bool, penalized: bool, ticks: u8, lines: &crate::ai::lines::AiLines) -> CutRule<'_> {
    CutRule {
        applies,
        penalized,
        off_course_ticks: ticks,
        licence: true,
        lines,
        distance: 0,
    }
}

#[test]
fn the_course_cut_counts_and_flags() {
    use crate::course::{CoursePoint, ProbeHit};
    let lines = crate::ai::lines::AiLines::default();
    let t = crate::classic::ClassicTables {
        sine: vec![0; 5120],
        ..Default::default()
    };
    let s = crate::resources::SurfaceTables::default();
    let pts = [CoursePoint::default(); 4];
    let miss = ProbeHit {
        height: 0x7FFF_FFFF,
        ..Default::default()
    };
    let grass = ProbeHit {
        surface: 2,
        height: 100,
        ..Default::default()
    };
    let road = ProbeHit {
        surface: 0,
        height: 100,
        ..Default::default()
    };
    let run = |hits: [ProbeHit; 4], r: &CutRule| {
        let mut g = crate::components::car::Ground::default();
        let mut wg = crate::components::wheel::WheelGround::default();
        probe_results(&hits, &pts, &s, &t, false, r, &mut g, &mut wg)
    };
    // all four out of bounds: 255 and a cut
    assert_eq!(
        run([miss; 4], &rule(true, false, 0, &lines)),
        Some(CutCheck {
            off_course_ticks: 255,
            penalty: Some(Penalty::CourseCut)
        })
    );
    // a license: four wheels on the grass count up and cut
    assert_eq!(
        run([grass; 4], &rule(true, false, 0, &lines)),
        Some(CutCheck {
            off_course_ticks: 1,
            penalty: Some(Penalty::CourseCut)
        })
    );
    // back on the road: the counter clears, no penalty
    assert_eq!(
        run([road, grass, grass, grass], &rule(true, false, 3, &lines)),
        Some(CutCheck {
            off_course_ticks: 0,
            penalty: None
        })
    );
    // the rule does not apply (a race, the AI, a dirt course) or the lap already has a penalty: nothing
    assert_eq!(run([miss; 4], &rule(false, false, 0, &lines)), None);
    assert_eq!(run([miss; 4], &rule(true, true, 0, &lines)), None);
}

#[test]
fn the_lap_line_clears_the_penalty_and_the_counter() {
    use race::laps::{LineContext, LineEvent, lap_lines};
    use race::resources::{CourseTiming, RaceClock, TickRate};
    use classic_core::units::{CourseDistanceQ, Mph100};
    let course = CourseTiming {
        length: CourseDistanceQ(1 << 24),
        ..Default::default()
    };
    let cx = LineContext {
        course: &course,
        clock: RaceClock::default(),
        rate: TickRate(30),
        kind: RaceKind::from_code(6).unwrap(),
    };
    let mut p = LapProgress {
        lap: 1,
        penalty: Penalty::CourseCut,
        off_course_ticks: 255,
        ..Default::default()
    };
    let mut out = Vec::new();
    lap_lines(
        &mut p,
        CourseDistanceQ((1 << 24) - 100),
        CourseDistanceQ(100),
        Mph100(0),
        &cx,
        &mut out,
    );
    assert_eq!(p.lap, 2);
    assert_eq!((p.penalty, p.off_course_ticks), (Penalty::None, 0));
    assert!(
        out.iter().any(|e| matches!(
            e,
            LineEvent::Lap {
                penalty: Penalty::CourseCut,
                ..
            }
        )),
        "the lap record keeps the flag: {out:?}"
    );
}
