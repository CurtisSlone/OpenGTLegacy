use super::*;

fn rules(kind: u8) -> LicenceRules {
    LicenceRules {
        kind: TestKind::from_code(kind),
        laps: 2,
        stop_box: StopBox::from_rules(36, 18),
    }
}

fn sample(centre_m: i32, v: [i32; 3], off: u8) -> StopSample {
    let c = centre_m << 16;
    StopSample {
        wheel_distance: [c - (2 << 16), c - (2 << 16), c + (2 << 16), c + (2 << 16)].map(CourseDistanceQ),
        course_length: CourseDistanceQ(2000 << 16),
        velocity: v,
        wheels_off_road: off,
        clock: ClockUnits(77_700),
        line_time: RaceTimeMs(0),
        rate: TickRate::CLASSIC,
    }
}

#[test]
fn the_norm_is_octagonal() {
    assert_eq!(speed_norm([100, 0, 0]), 100);
    assert_eq!(speed_norm([-50, 100, 33]), 120);
    assert_eq!(speed_norm([-568, 1137, 379]), 1373);
    assert_eq!(speed_norm([1000, 300, 252]), 1138);
}

#[test]
fn stop_box_decisions() {
    let r = rules(2);
    let go = |c, v, off| tick_check(LicenceStatus::Running, Penalty::None, &r, || sample(c, v, off));
    assert_eq!(
        go(373, [0, 0, 0], 0),
        LicenceStatus::Passed {
            time: RaceTimeMs(25_900)
        }
    );
    assert_eq!(
        go(373, [100, 0, 0], 0),
        LicenceStatus::Passed {
            time: RaceTimeMs(25_902)
        }
    );
    assert_eq!(
        go(373, [1137, 0, 0], 0),
        LicenceStatus::Passed {
            time: RaceTimeMs(25_933)
        }
    );
    assert_eq!(go(373, [1138, 0, 0], 0), LicenceStatus::Running);
    assert_eq!(go(373, [0, 0, 0], 1), LicenceStatus::Failed(LicenceFail::OffCourse));
    assert_eq!(go(350, [0, 0, 0], 0), LicenceStatus::Running);
    assert_eq!(go(380, [5000, 0, 0], 0), LicenceStatus::Failed(LicenceFail::Overshoot));
}

#[test]
fn penalties_fail_any_kind_and_a_finished_test_stays() {
    for k in [2, 3, 5] {
        let r = rules(k);
        assert_eq!(
            tick_check(LicenceStatus::Running, Penalty::CourseCut, &r, || unreachable!()),
            LicenceStatus::Failed(LicenceFail::OffCourse)
        );
        assert_eq!(
            tick_check(LicenceStatus::Running, Penalty::HardHit, &r, || unreachable!()),
            LicenceStatus::Failed(LicenceFail::Crash)
        );
    }
    let done = LicenceStatus::Passed { time: RaceTimeMs(5) };
    assert_eq!(tick_check(done, Penalty::HardHit, &rules(2), || unreachable!()), done);
    assert_eq!(
        tick_check(LicenceStatus::Running, Penalty::None, &rules(3), || unreachable!()),
        LicenceStatus::Running
    );
}

#[test]
fn line_passes() {
    let laps = rules(5);
    let lap1 = LineEvent::LicenceLap {
        lap: 1,
        at: RaceTimeMs(60_000),
    };
    let lap2 = LineEvent::LicenceLap {
        lap: 2,
        at: RaceTimeMs(120_001),
    };
    assert_eq!(
        line_pass(LicenceStatus::Running, &laps, &lap1, 3),
        LicenceStatus::Running
    );
    assert_eq!(
        line_pass(LicenceStatus::Running, &laps, &lap2, 3),
        LicenceStatus::Passed {
            time: RaceTimeMs(120_001)
        }
    );
    let p2p = rules(3);
    let s1 = LineEvent::LicenceSplit {
        sector: 1,
        time: RaceTimeMs(30_000),
    };
    let s2 = LineEvent::LicenceSplit {
        sector: 2,
        time: RaceTimeMs(45_000),
    };
    assert_eq!(line_pass(LicenceStatus::Running, &p2p, &s1, 3), LicenceStatus::Running);
    assert_eq!(
        line_pass(LicenceStatus::Running, &p2p, &s2, 3),
        LicenceStatus::Passed {
            time: RaceTimeMs(45_000)
        }
    );
}

#[test]
fn the_wrap_past_seven_eighths() {
    let mut s = sample(0, [0; 3], 0);
    s.wheel_distance = [
        CourseDistanceQ((1990) << 16),
        CourseDistanceQ(3 << 16),
        CourseDistanceQ(4 << 16),
        CourseDistanceQ(5 << 16),
    ];
    assert_eq!(s.extent(), (-(10 << 16), 5 << 16));
}

#[test]
fn classic_codes() {
    assert_eq!(LicenceStatus::Running.classic(), (0, 0, 359_999_999));
    assert_eq!(LicenceStatus::Failed(LicenceFail::Crash).classic(), (2, 5, 359_999_999));
    assert_eq!(
        LicenceStatus::Passed {
            time: RaceTimeMs(25_900)
        }
        .classic(),
        (1, 1, 25_900)
    );
}
