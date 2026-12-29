use super::*;
use crate::components::Shot;

fn shot(kind: ShotKind) -> Shot {
    Shot {
        eye: [1.5, -0.1, 1e-9],
        axes: [[1.0, 0.0, 0.0], [0.0, 0.1 + 0.2, 1.0 / 3.0], [0.0, 0.0, -1.0]],
        fov_y: 0.7,
        shift: [0.0, -0.04],
        x_scale: 1.1,
        lod_zoom: 1.0,
        kind,
        target: 2,
        cut: true,
    }
}

/// A world of two cars and two views with every kept value set, a frame taken after each change.
fn tape() -> Tape {
    let mut w = RaceWorld::new(2, 2).expect("a world");
    w.course.track.length_m = 4012.75;
    w.vehicle.body.rows[1] = Body {
        radius_m: 2.25,
        half_width_m: 0.875,
    };
    let mut t = Tape::begin(&w);
    t.push(&w);
    w.game.clock = Clock {
        tick: 7,
        dt_s: 1.0 / 60.0,
        phase: Phase::Running,
        paused: true,
        hold_left_s: 0.25,
        hold_s: 6.5,
    };
    w.physics.motion.rows[0].position = [-12.0, 0.000_001, 3.0e10];
    w.physics.motion.rows[1].rotation = [[0.6, 0.0, -0.8], [0.0, 1.0, 0.0], [0.8, 0.0, 0.6]];
    w.physics.progress.rows[1] = Progress {
        lap: -1,
        distance_m: 4000.125,
        section: Some(31),
    };
    w.race.standing.rows[0].place = 2;
    w.input.controls.rows[1] = Controls {
        view_change: true,
        look_back: false,
        camera_mode: true,
        car_ahead: false,
        car_behind: true,
    };
    w.camera.shot.rows[0] = Some(shot(ShotKind::Chase(1)));
    w.camera.mirror.rows[0] = Some(shot(ShotKind::OnBoard(0)));
    w.camera.shot.rows[1] = Some(shot(ShotKind::Course(12)));
    t.push(&w);
    for kind in [ShotKind::FlyBy, ShotKind::Free] {
        w.camera.shot.rows[1] = Some(shot(kind));
        w.game.clock.phase = Phase::Finished;
        t.push(&w);
    }
    t
}

#[test]
fn a_tape_reads_back_as_it_was_written() {
    let t = tape();
    let text = t.to_text();
    assert_eq!(Tape::parse(&text), Ok(t), "{text}");
}

#[test]
fn comments_and_blank_lines_are_skipped() {
    let t = tape();
    let text = format!(
        "# a comment\n\n{}",
        t.to_text().replace("\ntick", "\n# between\n\ntick")
    );
    assert_eq!(Tape::parse(&text), Ok(t));
}

#[test]
fn a_frame_loads_its_inputs_into_a_world() {
    let t = tape();
    let f = &t.frames[1];
    let mut w = RaceWorld::new(2, 2).expect("a world");
    assert!(f.load(&mut w));
    let back = Frame::of(&w);
    assert_eq!((back.clock, &back.cars), (f.clock, &f.cars));
    assert_eq!(back.views[1].controls, f.views[1].controls);
    assert_eq!(back.views[0].shot, None, "the shots are the camera's to write");
    assert!(!f.load(&mut RaceWorld::new(3, 2).expect("a world")), "other car rows");
}

#[test]
fn broken_tapes_name_the_line() {
    let good = tape().to_text();
    let line_of = |needle: &str| good.lines().position(|l| l.starts_with(needle)).expect("the line") + 1;
    let cases = [
        ("", 1),
        ("tape 2\n", 1),
        ("tape 1\ncar 0 0 0 0 1 0 0 0 1 0 0 0 1 0 0 - 1\n", 2),
        ("tape 1\nwhat 1\n", 2),
    ];
    for (text, line) in cases {
        assert_eq!(Tape::parse(text).map_err(|e| e.line), Err(line), "{text:?}");
    }
    let bad = good.replacen("car 1 ", "car 0 ", 1);
    assert_eq!(Tape::parse(&bad).map_err(|e| e.line), Err(line_of("car 1 ")));
    let bad = good.replacen("chase:1", "dolly:1", 1);
    assert_eq!(Tape::parse(&bad).map_err(|e| e.line), Err(line_of("shot 0 ")));
    let bad = good.replacen("track 4012.75", "track 4012.75 9", 1);
    assert_eq!(Tape::parse(&bad).map_err(|e| e.line), Err(2));
}
