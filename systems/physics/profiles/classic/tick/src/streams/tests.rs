use super::*;

fn stream(cap: i16) -> InputStream {
    let mut s = InputStream {
        data: StreamData {
            at: 0,
            bytes: vec![0; cap as usize],
        },
        ..Default::default()
    };
    s.reset(false, cap);
    s
}

fn cmd(b: u8, steer: u8) -> PadCommand {
    PadCommand {
        flags: 1,
        buttons: b,
        steer,
        throttle_step: 3,
        brake_step: 0,
    }
}

#[test]
fn a_whole_recording_plays_every_command() {
    // LICENSE-REMAKE: a drive's commands as GT2's recorder writes them, then played: every command, in order
    let cmds: Vec<PadCommand> = (0..3000u32)
        .map(|t| {
            cmd(
                (t / 400) as u8 & 0xC4,
                if t % 7 < 3 { 128 } else { (t * 13 % 256) as u8 },
            )
        })
        .collect();
    let (ticks, bytes) = record_all(&cmds).unwrap();
    assert_eq!(ticks as usize, cmds.len() + 1);
    let mut s = InputStream {
        recorded: ticks,
        data: StreamData { at: 0, bytes },
        ..Default::default()
    };
    s.reset(true, RACE_CAPACITY);
    let played: Vec<PadCommand> = std::iter::from_fn(|| s.play()).collect();
    assert_eq!(played, cmds);
    // too much for a race stream: refused
    let noisy: Vec<PadCommand> = (0..20_000u32).map(|t| cmd(t as u8, (t * 7) as u8)).collect();
    assert!(record_all(&noisy).is_none());
}

#[test]
fn a_recorded_stream_plays_back() {
    let mut s = stream(512);
    let mut cmds = Vec::new();
    for t in 0..400u32 {
        let c = cmd((t / 37) as u8 & 0x3F, if t % 90 < 45 { 128 } else { (t % 256) as u8 });
        cmds.push(c);
        s.record(&c);
    }
    s.finish(false);
    assert_eq!(s.recorded, 400);
    s.reset(true, 512);
    let played: Vec<PadCommand> = std::iter::from_fn(|| s.play()).collect();
    // the last tick is never played
    assert_eq!(played.len(), 399);
    assert_eq!(&played[..], &cmds[..399]);
}

fn race(n: usize) -> InputStreams {
    let place = |slot| StreamPlace { slot, entry: None };
    InputStreams {
        streams: (0..n as u8).map(|k| (place(k), stream(0x400))).collect(),
        car_stream: (0..n as u8).map(|k| Some(place(k))).collect(),
        car_slot: (0..n as i16).collect(),
        lap_entry: vec![0; n],
        lap_step: vec![0; n],
        ..Default::default()
    }
}

#[test]
fn players_record_and_their_replay_ends_the_drive() {
    let steps: [i16; 16] = core::array::from_fn(|k| 273 * k as i16);
    let cx = |driver_kind, replay, jingle| InputContext {
        driver_kind,
        replay,
        licence: false,
        time_trial: false,
        jingle,
        pedal_steps: &steps,
    };
    let mut s = race(2);
    s.pads = [cmd(4, 128), cmd(8, 100)];
    for t in 0..50u16 {
        let (r1, o1) = input_record(&mut s, 0, &cx(2, false, 0));
        let (r2, _) = input_record(&mut s, 1, &cx(3, false, 0));
        assert_eq!((r1, o1.replay_over), (s.pads[0].record(&steps), false));
        assert_eq!(r2, s.pads[1].record(&steps));
        assert_eq!(s.record_book.count, t + 1);
    }
    // the jingle limit closes the streams
    input_record(&mut s, 0, &cx(2, false, 300));
    assert_eq!(s.stream(StreamPlace { slot: 0, entry: None }).unwrap().ended, 1);
    // played back: the commands, then the end (exit)
    for (_, st) in s.streams.iter_mut() {
        st.reset(true, 0x400);
    }
    let mut over = 0;
    for _ in 0..60 {
        let (r, o) = input_record(&mut s, 0, &cx(2, true, 0));
        if o.replay_over {
            over += 1;
        } else {
            assert_eq!(r, s.pads[0].record(&steps));
        }
    }
    assert!(over > 0);
}

#[test]
fn the_ghost_plays_under_the_play_book() {
    let steps = [0i16; 16];
    let cx = InputContext {
        driver_kind: 1,
        replay: false,
        licence: false,
        time_trial: true,
        jingle: 0,
        pedal_steps: &steps,
    };
    let mut s = race(2);
    s.play_book.state = 3;
    let before = s.stream(StreamPlace { slot: 1, entry: None }).unwrap().clone();
    input_record(&mut s, 1, &cx);
    assert_eq!(s.stream(StreamPlace { slot: 1, entry: None }).unwrap(), &before);
    s.play_book.state2 = 1;
    input_record(&mut s, 1, &cx);
    assert_eq!(s.play_book.count, 1);
}

#[test]
fn long_runs_take_varints() {
    for n in [7u32, 8, 130, 20000, 3_000_000] {
        let mut s = stream(64);
        for _ in 0..n {
            s.record(&cmd(4, 128));
        }
        s.record(&cmd(5, 128));
        s.finish(false);
        s.reset(true, 64);
        let played: Vec<PadCommand> = std::iter::from_fn(|| s.play()).collect();
        assert_eq!(played.len() as u32, n);
        assert!(played.iter().all(|c| c.buttons == 4));
    }
}
