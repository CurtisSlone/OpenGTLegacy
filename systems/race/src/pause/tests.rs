use super::*;

#[test]
fn start_pauses_and_continue_resumes() {
    let mut p = PauseState::default();
    let none = FinishSequence::default();
    let start = RacePad {
        pressed: Buttons::START,
        connected: true,
        ..Default::default()
    };
    assert_eq!(p.frame_head(&start, ReplayMode::Live, &none), FrameHead::PauseEntered);
    assert_eq!(
        p.frame_head(
            &RacePad {
                connected: true,
                ..Default::default()
            },
            ReplayMode::Live,
            &none
        ),
        FrameHead::Paused
    );
    let idle = RacePad {
        connected: true,
        ..Default::default()
    };
    assert_eq!(p.menu(&idle), MenuOutcome::Stay);
    assert_eq!(p.blink, 1);
    let down = RacePad {
        pressed: Buttons::DOWN,
        connected: true,
        ..Default::default()
    };
    p.menu(&down);
    assert_eq!((p.cursor, p.blink), (1, 0));
    let ok = RacePad {
        pressed: Buttons(0x0800),
        connected: true,
        ..Default::default()
    };
    assert_eq!(p.menu(&ok), MenuOutcome::Exit);
    assert_eq!((p.cursor, p.blink), (0, -1));
    // after the finish Start does not pause; a lost pad in a replay does not either
    let mut q = PauseState::default();
    assert_eq!(
        q.frame_head(
            &start,
            ReplayMode::Live,
            &FinishSequence {
                frames: Some(3),
                badge: None
            }
        ),
        FrameHead::Run
    );
    assert_eq!(
        q.frame_head(&RacePad::default(), ReplayMode::Replay, &none),
        FrameHead::Run
    );
    assert_eq!(q.frame_head(&start, ReplayMode::Attract, &none), FrameHead::DemoEnd);
}
