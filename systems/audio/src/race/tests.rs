use super::*;

/// A race of one player whose car has no content ID, so no recordings.
fn one_car(rpm: f32) -> Tick {
    let mut t = Tick { cues: [180, 120, 60, 0], ..Tick::default() };
    t.players[0] = Some(Player { input: CarInput { rpm, ..CarInput::default() }, ..Player::default() });
    t
}

fn starts(cs: &[Command]) -> usize {
    cs.iter().filter(|c| matches!(c, Command::Start { .. })).count()
}

#[test]
fn a_car_with_no_recordings_plays_the_tone_live_and_nothing_at_once() {
    let mut live = Race::new(Reading::LIVE, Listen::default());
    let t = one_car(4000.0);
    assert_eq!(starts(&live.frame(Some(&t), false, &mut |_| ())), 0, "the picture is loading");
    assert_eq!(starts(&live.frame(Some(&t), true, &mut |_| ())), 1);
    assert!(live.frame(Some(&t), true, &mut |_| ()).is_empty(), "nothing changed");
    let paused = Tick { paused: true, ..t.clone() };
    assert!(matches!(live.frame(Some(&paused), true, &mut |_| ()).as_slice(), [Command::Stop { .. }]));
    assert_eq!(starts(&live.frame(Some(&t), true, &mut |_| ())), 1);
    assert!(matches!(live.frame(None, true, &mut |_| ()).as_slice(), [Command::Stop { .. }]));

    let mut at_once = Race::new(Reading::AT_ONCE, Listen::default());
    assert!(at_once.frame(Some(&t), true, &mut |_| ()).is_empty());
}

#[test]
fn a_new_mixer_is_told_everything_again() {
    let mut r = Race::new(Reading::LIVE, Listen::default());
    let t = one_car(4000.0);
    assert_eq!(starts(&r.frame(Some(&t), true, &mut |_| ())), 1);
    r.forget();
    assert_eq!(starts(&r.frame(Some(&t), true, &mut |_| ())), 1);
}

#[test]
fn solo_keeps_only_the_voices_it_names() {
    let level = |solo: &[usize]| {
        let listen = Listen { solo: solo.to_vec(), ..Listen::default() };
        let mut r = Race::new(Reading::LIVE, listen);
        match r.frame(Some(&one_car(4000.0)), true, &mut |_| ()).as_slice() {
            [Command::Start { left, .. }] => *left,
            cs => panic!("{cs:?}"),
        }
    };
    assert!(level(&[]) > 0.0 && level(&[crate::ENGINE_VOICE]) > 0.0);
    assert_eq!(level(&[START_SOLO]), 0.0);
}

#[test]
fn a_car_that_cannot_be_read_is_said_once_and_plays_the_tone() {
    let mut t = one_car(4000.0);
    let key = ("gt2-none".to_string(), PathBuf::from("/nonexistent/gtl-race-sound"), 0);
    t.players[0].as_mut().unwrap().key = Some(key);
    // at once: the note comes with the tick, and nothing plays
    let mut said = Vec::new();
    let mut r = Race::new(Reading::AT_ONCE, Listen::default());
    for _ in 0..2 {
        let cs = r.frame(Some(&t), true, &mut |n| said.push(matches!(n, Note::Failed { car: "gt2-none", .. })));
        assert!(cs.is_empty());
    }
    assert_eq!(said, [true]);
    // live: silent while a worker reads, then the note and the tone
    let mut r = Race::new(Reading::LIVE, Listen::default());
    let (mut failed, mut started) = (0, 0);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while started == 0 && std::time::Instant::now() < end {
        let cs = r.frame(Some(&t), true, &mut |n| failed += usize::from(matches!(n, Note::Failed { .. })));
        started += starts(&cs);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!((failed, started), (1, 1));
}

#[test]
fn an_ear_by_the_road_looks_at_the_car() {
    let e = looking([0.0, 1.0, 0.0], [0.0, 0.0, 10.0]);
    assert_eq!((e.place, e.right, e.velocity), ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0; 3]));
    assert_eq!(looking([1.0; 3], [1.0; 3]).right, [1.0, 0.0, 0.0]);
}
