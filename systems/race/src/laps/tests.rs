use super::*;
use classic_core::units::ClockUnits;

fn course() -> CourseTiming<Classic> {
    // Red Rock Valley (the 05357 race): length and the three sector lines
    CourseTiming {
        length: CourseDistanceQ(268_697_599),
        sector_lines: vec![
            CourseDistanceQ(70_214_855),
            CourseDistanceQ(131_787_902),
            CourseDistanceQ(219_415_247),
        ],
        point_to_point: false,
        dirt: false,
    }
}

fn cx(c: &CourseTiming<Classic>, clock: u32) -> LineContext<'_> {
    LineContext {
        course: c,
        clock: RaceClock {
            units: ClockUnits(clock),
            ..Default::default()
        },
        rate: TickRate::CLASSIC,
        kind: RaceKind::Race,
    }
}

#[test]
fn first_crossing_starts_lap_one_untimed() {
    let c = course();
    let mut p = LapProgress::default();
    let mut ev = vec![];
    let m = lap_lines(
        &mut p,
        CourseDistanceQ(268_600_000),
        CourseDistanceQ(50_000),
        Mph100(9000),
        &cx(&c, 3000),
        &mut ev,
    );
    assert_eq!(m, Motion::Forward);
    assert_eq!((p.lap, p.line_time), (1, RaceTimeMs(0)));
    assert!(ev.is_empty());
}

#[test]
fn lap_line_interpolates_and_resets_the_lap() {
    let c = course();
    let mut p = LapProgress {
        lap: 1,
        sector: 3,
        line_time: RaceTimeMs(0),
        lap_top_speed: Mph100(11000),
        ..Default::default()
    };
    let mut ev = vec![];
    // 97,599 before the line, 100,000 after: frac = 97599*100/197599 = 49
    lap_lines(
        &mut p,
        CourseDistanceQ(268_600_000),
        CourseDistanceQ(100_000),
        Mph100(9000),
        &cx(&c, 300_000),
        &mut ev,
    );
    let t = RaceTimeMs((300_000 + 49) / 3);
    assert_eq!(
        ev,
        vec![
            LineEvent::Board {
                lap: 0,
                sector: 3,
                at: t
            },
            LineEvent::Lap {
                lap: 1,
                at: t,
                time: t,
                top_speed: Mph100Value(11000),
                penalty: Penalty::None
            },
        ]
    );
    assert_eq!((p.lap, p.sector, p.line_time, p.lap_top_speed), (2, 0, t, Mph100(9000)));
}

/// Put back by the AI's rescue on either side of the lap line, once and twice, a car has the laps it drove.
#[test]
fn a_car_set_down_at_the_lap_line_keeps_its_laps() {
    const M: i32 = 1 << 16;
    let c = course();
    let len = c.length;
    // (meters past the line where it stood, where it was set down; below 0 behind the line)
    let cases: [(&str, &[(i32, i32)]); 6] = [
        ("past it, behind it", &[(1, -1)]),
        ("past it, past it", &[(20, 5)]),
        ("behind it", &[(-2, -17)]),
        ("past it, behind it, again", &[(1, -1), (-1, -16)]),
        ("past it, past it, behind it", &[(16, 1), (1, -1)]),
        ("past it, behind it, over it, behind it", &[(1, -1), (2, -1)]),
    ];
    for (name, downs) in cases {
        let d = |m: i32| CourseDistanceQ(if m < 0 { len.0 + m * M } else { m * M });
        // lap 2 begins when the car is first over the line
        let first = downs[0].0;
        let mut p = LapProgress { lap: if first < 0 { 1 } else { 2 }, sector: if first < 0 { 3 } else { 0 }, ..Default::default() };
        let mut ev = vec![];
        let mut at = d(first);
        let mut drive = |p: &mut LapProgress, at: &mut CourseDistanceQ, to: i32| {
            lap_lines(p, *at, d(to), Mph100(0), &cx(&c, 0), &mut ev);
            *at = d(to);
        };
        for &(from, to) in downs {
            if at != d(from) {
                drive(&mut p, &mut at, from);
            }
            set_down(&mut p, at, d(to));
            at = d(to);
        }
        drive(&mut p, &mut at, 30);
        assert_eq!((p.lap, p.sector, p.backward_over_line), (2, 0, false), "{name}");
        assert_eq!(ev.len(), if first < 0 { 2 } else { 0 }, "{name}: {ev:?}");
        // and the next lap counts
        let mut short = LapProgress { lap: 2, ..Default::default() };
        set_down(&mut short, CourseDistanceQ(60 * M), CourseDistanceQ(109 * M));
        assert!(short.backward_over_line, "a 110 m loop, put back 61 m");
        short.backward_over_line = false;
        set_down(&mut short, CourseDistanceQ(M), CourseDistanceQ(3 * M));
        assert!(!short.backward_over_line, "set down where it stood");
        let last = CourseDistanceQ(len.0 - M);
        lap_lines(&mut p, last, d(1), Mph100(0), &cx(&c, 0), &mut ev);
        assert_eq!(p.lap, 3, "{name}");
    }
}

#[test]
fn backward_and_over_the_line_backward() {
    let c = course();
    let mut p = LapProgress {
        lap: 1,
        ..Default::default()
    };
    let mut ev = vec![];
    assert_eq!(
        lap_lines(
            &mut p,
            CourseDistanceQ(1000),
            CourseDistanceQ(900),
            Mph100(0),
            &cx(&c, 0),
            &mut ev
        ),
        Motion::Backward
    );
    assert!(!p.backward_over_line);
    assert_eq!(
        lap_lines(
            &mut p,
            CourseDistanceQ(100),
            CourseDistanceQ(268_600_000),
            Mph100(0),
            &cx(&c, 0),
            &mut ev
        ),
        Motion::Backward
    );
    assert!(p.backward_over_line);
    // forward again over the line: clears the flag, no lap
    assert_eq!(
        lap_lines(
            &mut p,
            CourseDistanceQ(268_600_000),
            CourseDistanceQ(100),
            Mph100(0),
            &cx(&c, 0),
            &mut ev
        ),
        Motion::Forward
    );
    assert!(!p.backward_over_line);
    assert_eq!(p.lap, 1);
    assert!(ev.is_empty());
}

#[test]
fn sector_split() {
    let c = course();
    let mut p = LapProgress {
        lap: 1,
        sector: 0,
        line_time: RaceTimeMs(1000),
        ..Default::default()
    };
    let mut ev = vec![];
    lap_lines(
        &mut p,
        CourseDistanceQ(70_200_000),
        CourseDistanceQ(70_300_000),
        Mph100(0),
        &cx(&c, 30_000),
        &mut ev,
    );
    // frac = 14855 * 100 / 100000 = 14
    let t = RaceTimeMs(30_014 / 3);
    assert_eq!(
        ev,
        vec![
            LineEvent::Board {
                lap: 0,
                sector: 0,
                at: t
            },
            LineEvent::Split {
                sector: 0,
                time: RaceTimeMs(t.0 - 1000),
                penalty: Penalty::None
            }
        ]
    );
    assert_eq!(p.sector, 1);
}

#[test]
fn wrong_way_thresholds() {
    let mut p = LapProgress::default();
    let mut m = HudMessage::default();
    let fast = WrongWayInputs {
        speed: SpeedQ12(-6000),
        lateral_speed: SpeedQ12(0),
        contact: false,
        ai_controlled: false,
        racing: true,
    };
    wrong_way(&mut p, &mut m, Motion::Backward, &fast);
    assert_eq!((p.wrong_way, m.kind), (true, 1));
    let mid = WrongWayInputs {
        speed: SpeedQ12(4000),
        ..fast
    }; // 3906: between the thresholds
    wrong_way(&mut p, &mut m, Motion::Backward, &mid);
    assert_eq!(m.kind, 1);
    let slow = WrongWayInputs {
        speed: SpeedQ12(100),
        ..fast
    };
    wrong_way(&mut p, &mut m, Motion::Backward, &slow);
    assert_eq!(m.kind, 0);
    wrong_way(&mut p, &mut m, Motion::Forward, &slow);
    assert!(!p.wrong_way);
}
