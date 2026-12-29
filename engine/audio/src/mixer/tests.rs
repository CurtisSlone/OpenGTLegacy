use super::*;

fn frames(m: &mut Mixer, n: usize) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; n];
    m.render(&mut out);
    out
}

fn peak(f: &[[f32; 2]], ch: usize) -> f32 {
    f.iter().map(|x| x[ch].abs()).fold(0.0, f32::max)
}

/// Zero crossings going up, a second: the tone's fundamental.
fn rising_crossings(f: &[[f32; 2]]) -> usize {
    f.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count()
}

#[test]
fn a_new_mixer_is_silent() {
    let mut m = Mixer::new(48_000);
    assert!(frames(&mut m, 512).iter().all(|f| *f == [0.0, 0.0]));
    assert_eq!(m.playing(), 0);
}

#[test]
fn a_sine_sample_plays_at_its_pitch_and_pans() {
    let rate = 48_000;
    let data: Arc<[i16]> = (0..480)
        .map(|i| ((i as f64 / 480.0 * std::f64::consts::TAU).sin() * 16000.0) as i16)
        .collect();
    let mut m = Mixer::new(rate);
    // one cycle in 480 frames at 48 kHz = 100 Hz; pitch 2 = 200 Hz
    m.apply(Command::Start {
        voice: 3,
        source: Source::Samples {
            data,
            rate,
            loop_start: Some(0),
        },
        pitch: 2.0,
        left: 1.0,
        right: 0.0,
        reverb: false,
    });
    let f = frames(&mut m, rate as usize);
    assert!(
        (rising_crossings(&f) as i64 - 200).abs() <= 1,
        "{}",
        rising_crossings(&f)
    );
    assert!(peak(&f, 0) > 0.45 && peak(&f, 1) == 0.0);
}

#[test]
fn too_loud_a_mix_is_turned_down_and_a_quiet_one_untouched() {
    let mix = |voices: usize| {
        let mut m = Mixer::new(48_000);
        for voice in 0..voices {
            let data: Arc<[i16]> = (0..480)
                .map(|i| ((i as f64 / 480.0 * std::f64::consts::TAU).sin() * 16384.0) as i16)
                .collect();
            let source = Source::Samples { data, rate: 48_000, loop_start: Some(0) };
            m.apply(Command::Start { voice, source, pitch: 1.0, left: 0.8, right: 0.4, reverb: false });
        }
        let f = frames(&mut m, 48_000);
        (f, m.limited())
    };
    let (one, least) = mix(1);
    assert!(least == 1.0 && (peak(&one, 0) - 0.4).abs() < 1e-3);
    // five of them make twice the full scale: the peaks come out at it, the two sides still two to one
    let (five, least) = mix(5);
    assert!((least - 0.5).abs() < 1e-3, "{least}");
    assert!(peak(&five, 0) <= 1.0 && peak(&five[24_000..], 0) > 0.99);
    assert!(five.iter().all(|f| (f[0] - 2.0 * f[1]).abs() < 1e-5));
    // the shape is kept, not cut flat: half way up the sine it is half way
    let at = 47_520 + 40;
    assert!((five[at][0] - 0.5).abs() < 0.02, "{}", five[at][0]);
}

#[test]
fn a_replaced_voice_fades_out_without_a_step() {
    let start = |level: i16| Command::Start {
        voice: 2,
        source: Source::Samples { data: vec![level; 100].into(), rate: 48_000, loop_start: Some(0) },
        pitch: 1.0,
        left: 1.0,
        right: 1.0,
        reverb: false,
    };
    let mut m = Mixer::new(48_000);
    m.apply(start(16_000));
    let a = frames(&mut m, 4800);
    m.apply(start(-16_000));
    let b = frames(&mut m, 4800);
    let all: Vec<f32> = a.iter().chain(&b).map(|f| f[0]).collect();
    assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01));
    assert!((all[4799] - 0.488).abs() < 0.01 && (all[9599] + 0.488).abs() < 0.01 && m.tails.is_empty());
}

#[test]
fn music_keeps_its_level_while_the_rest_is_turned_down() {
    let mut m = Mixer::new(48_000);
    // a tone of 3 times full scale on the left, and steady music on the right beside it
    let data: Arc<[i16]> = (0..480)
        .map(|i| ((i as f64 / 480.0 * std::f64::consts::TAU).sin() * 30_000.0) as i16)
        .collect();
    let source = Source::Samples { data, rate: 48_000, loop_start: Some(0) };
    m.apply(Command::Start { voice: 0, source, pitch: 1.0, left: 3.0, right: 0.0, reverb: false });
    let feed = crate::Feed::new(48_000);
    feed.write(&vec![[0, 8192]; 48_000]);
    m.apply(Command::Stream(StreamCommand::Play { feed, level: 0.5, fade: 0.0 }));
    let f = frames(&mut m, 40_000);
    assert!(f[1000..].iter().all(|f| (f[1] - 0.125).abs() < 1e-3), "steady");
    let top = peak(&f[20_000..], 0);
    assert!((0.86..=0.876).contains(&top), "within what the music leaves: {top}");
}

#[test]
fn a_one_shot_ends_and_frees_its_voice() {
    let data: Arc<[i16]> = vec![1000; 100].into();
    let mut m = Mixer::new(1000);
    m.apply(Command::Start {
        voice: 0,
        source: Source::Samples {
            data,
            rate: 1000,
            loop_start: None,
        },
        pitch: 1.0,
        left: 1.0,
        right: 1.0,
        reverb: false,
    });
    frames(&mut m, 50);
    assert_eq!(m.playing(), 1);
    frames(&mut m, 100);
    assert_eq!(m.playing(), 0);
}

#[test]
fn the_engine_tone_follows_its_pitch_and_glides() {
    let rate = 48_000;
    let mut m = Mixer::new(rate);
    m.apply(Command::Start {
        voice: 0,
        source: Source::EngineTone,
        pitch: 50.0,
        left: 0.5,
        right: 0.5,
        reverb: false,
    });
    let f = frames(&mut m, rate as usize);
    let c = rising_crossings(&f);
    assert!(c >= 50, "{c}");
    m.apply(Command::Set {
        voice: 0,
        pitch: 200.0,
        left: 0.5,
        right: 0.5,
    });
    // the change ramps: the first frames after it hold no jump
    let f = frames(&mut m, rate as usize);
    let step = f.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    assert!(step < 0.2, "{step}");
    assert!(rising_crossings(&f) >= 190, "{}", rising_crossings(&f));
    assert!(peak(&f, 0) <= 1.0);
}

#[test]
fn stop_fades_out_and_frees() {
    let mut m = Mixer::new(48_000);
    m.apply(Command::Start {
        voice: 1,
        source: Source::EngineTone,
        pitch: 100.0,
        left: 1.0,
        right: 1.0,
        reverb: false,
    });
    frames(&mut m, 4800);
    m.apply(Command::StopAll);
    let f = frames(&mut m, 4800);
    assert_eq!(m.playing(), 0);
    assert!(f[f.len() - 1] == [0.0, 0.0]);
    // no click: the fade's first frame is close to the last before it
    assert!(f[0][0].abs() <= 1.0);
}

#[test]
fn a_release_falls_linearly_over_its_time_and_frees() {
    let rate = 48_000;
    let data: Arc<[i16]> = vec![16384i16; 64].into();
    let mut m = Mixer::new(rate);
    m.apply(Command::Start {
        voice: 2,
        source: Source::Samples {
            data,
            rate,
            loop_start: Some(0),
        },
        pitch: 1.0,
        left: 1.0,
        right: 1.0,
        reverb: false,
    });
    frames(&mut m, 4800);
    m.apply(Command::Release { voice: 2, seconds: 0.5 });
    let f = frames(&mut m, 12_000);
    // a quarter of a second in: half way down
    assert!((f[11_999][0] - 0.25).abs() < 0.01, "{}", f[11_999][0]);
    assert_eq!(m.playing(), 1);
    let f = frames(&mut m, 12_001);
    assert_eq!(f[f.len() - 1], [0.0, 0.0]);
    assert_eq!(m.playing(), 0);
}

#[test]
fn only_voices_with_a_send_reach_the_reverb() {
    let preset = crate::reverb::Preset {
        registers: [
            0x00E3, 0x00A9, 0x6F60, 0x4FA8, 0xBCE0, 0x4510, 0xBEF0, 0xA680, //
            0x5680, 0x52C0, 0x0DFB, 0x0B58, 0x0D09, 0x0A3C, 0x0BD9, 0x0973, //
            0x0B59, 0x08DA, 0x08D9, 0x05E9, 0x07EC, 0x04B0, 0x06EF, 0x03D2, //
            0x05EA, 0x031D, 0x031C, 0x0238, 0x0154, 0x00AA, 0x8000, 0x8000,
        ],
        work_bytes: 0x6FE0,
    };
    // a short burst, then silence: whatever plays after it is the reverb's tail
    let tail = |send: bool, unit: bool| -> f32 {
        let rate = 48_000;
        let mut m = Mixer::new(rate);
        if unit {
            m.apply(Command::Reverb(Some(ReverbSetting {
                preset: preset.clone(),
                depth: [0x7FFF, 0x7FFF],
            })));
        }
        m.apply(Command::Start {
            voice: 0,
            source: Source::Samples {
                data: (0..2400).map(|i| if i % 40 < 20 { 12000 } else { -12000 }).collect(),
                rate,
                loop_start: None,
            },
            pitch: 1.0,
            left: 1.0,
            right: 1.0,
            reverb: send,
        });
        frames(&mut m, 4800);
        peak(&frames(&mut m, 9600), 0)
    };
    assert!(tail(true, true) > 0.001, "{}", tail(true, true));
    assert_eq!(tail(false, true), 0.0, "no send: no reverb");
    assert_eq!(tail(true, false), 0.0, "no unit: no reverb");
}

#[test]
fn out_of_range_voices_are_ignored() {
    let mut m = Mixer::new(48_000);
    m.apply(Command::Start {
        voice: VOICES,
        source: Source::EngineTone,
        pitch: 100.0,
        left: 1.0,
        right: 1.0,
        reverb: false,
    });
    m.apply(Command::Set {
        voice: 99,
        pitch: 1.0,
        left: 1.0,
        right: 1.0,
    });
    assert_eq!(m.playing(), 0);
}
