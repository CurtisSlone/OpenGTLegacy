use super::*;

#[test]
fn hold_and_jingle() {
    let mut h = RaceHold {
        fields_left: Fields(3),
        jingle_timer: Fields(0),
    };
    h.frame(Fields(2));
    assert_eq!(h.fields_left, Fields(1));
    h.frame(Fields(2));
    assert_eq!(h.fields_left, Fields(0));
    h.jingle_timer = Fields(2);
    h.frame(Fields(2));
    assert_eq!(h.jingle_timer, Fields(4));
}

#[test]
fn countdown_beeps_and_go() {
    // the race's hold of 600 fields: countdown 840, beeps at 420 / 360 / 300, GO below 240
    let mut c = Countdown::start(Fields(600));
    let mut cues = vec![];
    for _ in 0..500 {
        if let Some(q) = c.frame(Fields(2)) {
            cues.push((c.fields.0, q));
        }
    }
    assert_eq!(
        cues,
        vec![
            (418, CountdownCue::Beep),
            (358, CountdownCue::Beep),
            (298, CountdownCue::Beep),
            (238, CountdownCue::Go)
        ]
    );
    // rolling start: hold 0 -> GO on the first frame
    let mut c = Countdown::start(Fields(0));
    assert_eq!(c.frame(Fields(2)), Some(CountdownCue::Go));
}

#[test]
fn finish_sequence_race_waits_at_315_then_ends() {
    let mut f = FinishSequence::default();
    assert_eq!(
        f.frame(RaceKind::Race, SkipPad::default(), 0),
        SequenceStep::Continue
    );
    f.start();
    for _ in 0..315 {
        assert_eq!(
            f.frame(RaceKind::Race, SkipPad::default(), 0),
            SequenceStep::Continue
        );
    }
    assert_eq!(f.frames, Some(315));
    assert_eq!(
        f.frame(RaceKind::Race, SkipPad::default(), 0),
        SequenceStep::Continue
    );
    assert_eq!(
        f.frame(
            RaceKind::Race,
            SkipPad {
                held: false,
                pressed: true
            },
            0,
        ),
        SequenceStep::End
    );
    assert_eq!(f.frames, Some(315));
    // the badges' timer: 0 at frame 158, one more per step and per frame waiting at a stop, held at 256
    let mut b = FinishSequence {
        frames: Some(150),
        badge: None,
    };
    for _ in 0..8 {
        b.frame(RaceKind::Race, SkipPad::default(), 0);
    }
    assert_eq!((b.frames, b.badge), (Some(158), None));
    b.frame(RaceKind::Race, SkipPad::default(), 0);
    assert_eq!((b.frames, b.badge), (Some(159), Some(1)));
    b.frame(
        RaceKind::Race,
        SkipPad {
            held: true,
            pressed: false,
        },
        0,
    );
    assert_eq!((b.frames, b.badge), (Some(162), Some(4)));
    for _ in 0..400 {
        b.frame(RaceKind::Race, SkipPad::default(), 0);
    }
    assert_eq!((b.frames, b.badge), (Some(315), Some(256)));
    let mut t = FinishSequence {
        frames: Some(150),
        badge: None,
    };
    for _ in 0..20 {
        t.frame(RaceKind::TimeTrial, SkipPad::default(), 0);
    }
    assert_eq!(t.badge, None);
    // Test Run: 198 frames, skip triples
    let mut t = FinishSequence {
        frames: Some(0),
        badge: None,
    };
    t.frame(
        RaceKind::TestRun,
        SkipPad {
            held: true,
            pressed: false,
        },
        0,
    );
    assert_eq!(t.frames, Some(3));
}
