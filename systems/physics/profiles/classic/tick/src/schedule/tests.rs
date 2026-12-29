use super::*;
use std::collections::BTreeMap;

#[test]
fn classic_tick_is_gt2s_order() {
    // PHYSICS-INVENTORY 3: A1..A9, B, C-E, F, G, H, I, J, K, after the input.
    let labels: Vec<&str> = CLASSIC_TICK.iter().map(|s| s.gt2).collect();
    assert_eq!(
        labels,
        [
            "input", "A1", "A2", "A3+A4", "A5", "A6", "A7", "A8", "A9", "B", "C-E", "F", "G", "H", "I", "J", "K"
        ]
    );
    // and the enum order is the slice order
    for (i, s) in CLASSIC_TICK.iter().enumerate() {
        assert_eq!(s.stage as usize, i, "{:?}", s.stage);
    }
}

fn tick_writers() -> BTreeMap<Data, Vec<usize>> {
    let mut m: BTreeMap<Data, Vec<usize>> = BTreeMap::new();
    for (i, s) in CLASSIC_TICK.iter().enumerate() {
        for (d, _) in s.writes {
            m.entry(*d).or_default().push(i);
        }
    }
    m
}

#[test]
fn tick_lags_match_the_order() {
    let writers = tick_writers();
    for (i, s) in CLASSIC_TICK.iter().enumerate() {
        for (d, w) in s.reads {
            match w {
                When::PrevTick => {
                    let ws = writers.get(d).unwrap_or_else(|| {
                        panic!(
                            "{:?} reads {d:?} from last tick, nothing in the tick writes it",
                            s.stage
                        )
                    });
                    assert!(
                        ws.iter().all(|&j| j >= i),
                        "{:?} reads last tick's {d:?} but {:?} writes it earlier",
                        s.stage,
                        ws
                    );
                }
                When::ThisTick => {
                    let ws = writers.get(d).unwrap_or_else(|| {
                        panic!("{:?} reads this tick's {d:?}, nothing in the tick writes it", s.stage)
                    });
                    assert!(
                        ws.iter().any(|&j| j <= i),
                        "{:?} reads this tick's {d:?} but it is written only later ({:?})",
                        s.stage,
                        ws
                    );
                }
                When::ThisFrame => {
                    assert!(
                        CLASSIC_FRAME[..frame_pos(CLASSIC_FRAME, FrameStep::Tick)]
                            .iter()
                            .any(|f| f.writes.iter().any(|(x, _)| x == d)),
                        "{:?}: {d:?} is not written by a frame step before the tick",
                        s.stage
                    );
                }
                When::Race => {
                    assert!(
                        RACE_SETUP.iter().any(|r| r.writes.iter().any(|(x, _)| x == d)),
                        "{:?}: {d:?} is not written at race set-up",
                        s.stage
                    );
                }
            }
        }
    }
}

fn frame_pos(frame: &[FrameSpec], step: FrameStep) -> usize {
    frame.iter().position(|f| f.step == step).unwrap()
}

/// Frame-level lags, with the tick step standing for every datum the tick writes.
fn check_frame(frame: &[FrameSpec]) {
    let tick_data: Vec<Data> = CLASSIC_TICK
        .iter()
        .flat_map(|s| s.writes.iter().map(|(d, _)| *d))
        .collect();
    let writes_at = |i: usize, d: Data| -> bool {
        frame[i].writes.iter().any(|(x, _)| *x == d) || (frame[i].step == FrameStep::Tick && tick_data.contains(&d))
    };
    for (i, f) in frame.iter().enumerate() {
        for (d, w) in f.reads {
            let ws: Vec<usize> = (0..frame.len()).filter(|&j| writes_at(j, *d)).collect();
            match w {
                When::ThisTick | When::ThisFrame => assert!(
                    ws.iter().any(|&j| j < i),
                    "{:?} reads this frame's {d:?}, written only after ({ws:?})",
                    f.step
                ),
                When::PrevTick => assert!(
                    !ws.is_empty() && ws.iter().all(|&j| j > i),
                    "{:?} reads last tick's {d:?}, written before ({ws:?})",
                    f.step
                ),
                When::Race => assert!(RACE_SETUP.iter().any(|r| r.writes.iter().any(|(x, _)| x == d))),
            }
        }
    }
}

#[test]
fn frame_lags_match_the_order() {
    check_frame(CLASSIC_FRAME);
    check_frame(MODERN_FRAME);
}

#[test]
fn classic_draws_last_tick_and_sound_uses_it_modern_fixes_both() {
    // Classic: the picture is drawn before the tick (shows last tick); the sound reads the order computed there.
    let c = |s| frame_pos(CLASSIC_FRAME, s);
    assert!(c(FrameStep::DrawPrevious) < c(FrameStep::Tick));
    assert!(c(FrameStep::Tick) < c(FrameStep::Camera) && c(FrameStep::Camera) < c(FrameStep::Sound));
    // Modern: tick, then view set-up, then sound, then the picture.
    let m = |s| frame_pos(MODERN_FRAME, s);
    assert!(m(FrameStep::Tick) < m(FrameStep::ViewSetup));
    assert!(m(FrameStep::ViewSetup) < m(FrameStep::Sound));
    assert!(m(FrameStep::Sound) < m(FrameStep::Render));
}

#[test]
fn one_writer_system_per_datum() {
    let mut owner: BTreeMap<Data, System> = BTreeMap::new();
    let all = CLASSIC_TICK
        .iter()
        .flat_map(|s| s.writes.iter())
        .chain(CLASSIC_FRAME.iter().flat_map(|f| f.writes.iter()))
        .chain(RACE_SETUP.iter().flat_map(|r| r.writes.iter()));
    for (d, sys) in all {
        if let Some(prev) = owner.insert(*d, *sys) {
            assert_eq!(prev, *sys, "{d:?} has two writers: {prev:?} and {sys:?}");
        }
    }
    // Modern: the same owners.
    for f in MODERN_FRAME {
        for (d, sys) in f.writes {
            assert_eq!(owner.get(d), Some(sys), "modern {d:?} writer {sys:?}");
        }
    }
}

#[test]
fn no_random_draw_inside_the_tick() {
    // SYSTEM-DATA-MAP 4 / RACE-FLOW 6: 0 draws in 19,460 race frames. Draws exist only in RACE_SETUP, and the
    // tick and frame data have no RNG datum.
    for s in CLASSIC_TICK {
        assert!(s.writes.iter().all(|(d, _)| *d != Data::RngStreams));
    }
    for f in CLASSIC_FRAME.iter().chain(MODERN_FRAME) {
        assert!(f.writes.iter().all(|(d, _)| *d != Data::RngStreams));
    }
    let drawn: Vec<RngStream> = RACE_SETUP.iter().flat_map(|r| r.draws.iter().copied()).collect();
    assert_eq!(drawn.len(), 8, "the eight streams of RNG.md 6, each drawn at one step");
}

#[test]
fn race_hold_gates() {
    // H11 + RACE-FLOW 1: collisions and the clock are skipped; controls, drivetrain and the body freeze the cars;
    // stage G keeps only the course distance (8003CDE8 writes it before its hold test: START-DIST).
    let skipped: Vec<&str> = CLASSIC_TICK
        .iter()
        .filter(|s| s.gates.contains(&Gate::HoldSkips))
        .map(|s| s.gt2)
        .collect();
    assert_eq!(skipped, ["B", "H"]);
    let frozen: Vec<&str> = CLASSIC_TICK
        .iter()
        .filter(|s| s.gates.contains(&Gate::HoldFreezes))
        .map(|s| s.gt2)
        .collect();
    assert_eq!(frozen, ["A6", "A9", "F", "G"]);
}

#[test]
fn the_named_lags_are_present() {
    // Tick timing: a few lags by name, so a reorder that drops one fails.
    let read = |st: TickStage, d: Data, w: When| CLASSIC_TICK[st as usize].reads.contains(&(d, w));
    assert!(read(TickStage::T1TimeStep, Data::TimeScale, When::PrevTick)); // dt uses last tick's band
    assert!(read(TickStage::T3TorqueAndGrip, Data::WheelLoad, When::PrevTick)); // loads lag one tick
    assert!(read(TickStage::T5Controls, Data::Speeds, When::PrevTick)); // steering limit: last tick's speed
    assert!(read(TickStage::T5Controls, Data::SlipDirection, When::ThisTick)); // ... this tick's slip angles
    assert!(read(TickStage::T5Controls, Data::CarDt, When::ThisTick)); // the AI: this tick's dt
    assert!(read(TickStage::T12Progress, Data::RaceClock, When::PrevTick)); // H8: lap lines before the clock
    assert!(read(TickStage::T11BodyPose, Data::LastCarDt, When::ThisTick)); // K3
    assert!(read(TickStage::T11BodyPose, Data::WheelOffsets, When::PrevTick)); // stroke: last tick's offsets
    // (VS-10 / VS-11, checked against the slice capture)
    assert!(read(TickStage::T2Aero, Data::Draft, When::PrevTick)); // draft factor: last tick's slipstream input
    assert!(read(TickStage::T4SlipDirection, Data::PatchVelocity, When::PrevTick)); // slip direction
    assert!(read(TickStage::T6SlipRatioDamage, Data::WheelSpin, When::PrevTick)); // slip ratio: last tick's spin
    assert!(read(TickStage::T7Assists, Data::Motion, When::PrevTick)); // measures: last tick's yaw rate
    assert!(read(
        TickStage::T8ForcesDrivetrainIntegration,
        Data::WheelSpin,
        When::PrevTick
    )); // tire forces
    assert!(read(
        TickStage::T8ForcesDrivetrainIntegration,
        Data::Contacts,
        When::PrevTick
    )); // side push
}
