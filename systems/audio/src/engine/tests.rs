use super::*;
use crate::bank::Recording;

fn rec(ref_rpm: u16, lo: i16, hi: i16) -> Recording {
    Recording {
        ref_rpm,
        lo_rpm: lo,
        hi_rpm: hi,
        volume: 0x4000,
        pitch: 4096,
        samples: vec![0i16; 56].into(),
        loop_start: 28,
    }
}

/// GT2's shape: the first from 0, points between, the last to 32767.
fn bank() -> Bank {
    Bank {
        recordings: vec![rec(1000, 0, 1000), rec(3000, 3000, 3000), rec(6000, 6000, i16::MAX)],
    }
}

fn car(rpm: f32) -> CarInput {
    CarInput {
        rpm,
        load: 1.0,
        throttle: 1.0,
        ..CarInput::default()
    }
}

#[test]
fn pick_alone_in_a_range_and_two_in_a_gap() {
    let b = bank();
    assert_eq!(pick(&b, 500.0), Some((Some(0), None)));
    assert_eq!(pick(&b, 2000.0), Some((Some(0), Some(1))));
    assert_eq!(pick(&b, 3000.0), Some((Some(1), None)));
    assert_eq!(pick(&b, 7000.0), Some((Some(2), None)));
}

#[test]
fn equal_power_crossfade_in_a_gap() {
    let b = bank();
    // halfway from 1000 to 3000: both at sin(45 deg)
    let a = crossfade(&b, 0, Some(1), 2000.0);
    let c = crossfade(&b, 1, Some(0), 2000.0);
    assert!((a - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-4 && (a - c).abs() < 1e-4);
    assert!((a * a + c * c - 1.0).abs() < 1e-4);
    // near the lower recording it dominates
    assert!(crossfade(&b, 0, Some(1), 1100.0) > 0.99);
    assert!(crossfade(&b, 1, Some(0), 1100.0) < 0.1);
}

#[test]
fn pitch_is_linear_in_rpm() {
    let b = bank();
    assert!((pitch(&b, 1, 3000.0) - 1.0).abs() < 1e-6);
    assert!((pitch(&b, 1, 6000.0) - 2.0).abs() < 1e-6);
}

#[test]
fn a_recording_keeps_its_voice_as_the_rpm_crosses() {
    let banks = CarBanks {
        id: "t".into(),
        engine: Some(bank()),
        ..CarBanks::default()
    };
    let mut p = EnginePlayer::new(banks);
    let a = p.frame(Some(&car(500.0)));
    assert!(matches!(a.as_slice(), [Command::Start { voice: 1, .. }]));
    // into the gap: recording 0 stays on voice 1, recording 1 starts on voice 2
    let b = p.frame(Some(&car(2000.0)));
    assert!(
        matches!(
            b.as_slice(),
            [Command::Set { voice: 1, .. }, Command::Start { voice: 2, .. }]
        ),
        "{b:?}"
    );
    // onto recording 1 alone: it keeps voice 2, voice 1 stops
    let c = p.frame(Some(&car(3000.0)));
    assert!(
        matches!(
            c.as_slice(),
            [Command::Stop { voice: 1 }, Command::Set { voice: 2, .. }]
        ),
        "{c:?}"
    );
    // pause stops what plays
    let d = p.frame(None);
    assert_eq!(d, vec![Command::Stop { voice: 2 }]);
}

/// IDLESOUND: at idle and when coasting GT2 keeps both layers on: the closed throttle's
/// mix bytes (intake 48 declutched, exhaust 32 of 128) give GT2's levels, not silence.
#[test]
fn idle_and_coasting_play_both_layers_at_gt2_levels() {
    let banks = CarBanks {
        id: "t".into(),
        engine: Some(bank()),
        exhaust: Some(bank()),
        ..CarBanks::default()
    };
    let mut p = EnginePlayer::new(banks);
    let idle = CarInput {
        rpm: 600.0,
        load: 48.0 / 128.0,
        throttle: 32.0 / 128.0,
        ..car(600.0)
    };
    let a = p.frame(Some(&idle));
    let levels: Vec<(usize, f32)> = a
        .iter()
        .filter_map(|c| match c {
            Command::Start { voice, left, .. } => Some((*voice, *left)),
            _ => None,
        })
        .collect();
    let want_a = ENGINE_MIX * 48.0 / 128.0 * CENTER_PAN;
    let want_b = EXHAUST_MIX * 32.0 / 128.0 * CENTER_PAN;
    assert_eq!(levels.len(), 2, "{a:?}");
    assert!((levels[0].1 - want_a).abs() < 1e-6 && levels[0].0 == FIRST_VOICE);
    assert!((levels[1].1 - want_b).abs() < 1e-6 && levels[1].0 == FIRST_VOICE + 2);
    assert!(want_a > 0.1 && want_b > 0.1);
}

/// REVERB: the inside view plays GT2's inside mix (intake 0x3000, exhaust 0x1800 of
/// 0x4000), and the layers' voices feed the reverb.
#[test]
fn the_inside_view_mix_and_the_layers_reverb_sends() {
    let banks = CarBanks {
        id: "t".into(),
        engine: Some(bank()),
        exhaust: Some(bank()),
        ..CarBanks::default()
    };
    let idle = |inside| CarInput {
        load: 48.0 / 128.0,
        throttle: 32.0 / 128.0,
        inside,
        ..car(600.0)
    };
    let starts = |cs: Vec<Command>| -> Vec<(usize, f32, bool)> {
        cs.into_iter()
            .filter_map(|c| match c {
                Command::Start {
                    voice, left, reverb, ..
                } => Some((voice, left, reverb)),
                _ => None,
            })
            .collect()
    };
    let out = starts(EnginePlayer::new(banks.clone()).frame(Some(&idle(false))));
    let ins = starts(EnginePlayer::new(banks).frame(Some(&idle(true))));
    assert_eq!(out.len(), 2);
    assert!(
        out.iter().chain(&ins).all(|s| s.2),
        "every layer voice feeds the reverb"
    );
    assert!((ins[0].1 - 0.75 * 48.0 / 128.0 * CENTER_PAN).abs() < 1e-6, "{ins:?}");
    assert!((ins[1].1 - 0.375 * 32.0 / 128.0 * CENTER_PAN).abs() < 1e-6, "{ins:?}");
    assert!(ins[0].1 > out[0].1 && ins[1].1 < out[1].1);
}

/// GT2's whine, kerb and dirt of the player's car (`800146D8` riding, `800784B8`).
#[test]
fn the_whine_the_kerb_and_the_dirt_loop_at_gt2s_levels() {
    let tone = |pitch| Some(crate::effects::LoopTone {
        effect: crate::bank::Effect {
            volume: 0x2000,
            pitch,
            samples: vec![0i16; 28].into(),
            loop_start: Some(0),
        },
        release_s: 0.1,
    });
    let loops = Some(std::sync::Arc::new([tone(2048), tone(4096), tone(4096)]));
    let mut p = EnginePlayer::new(CarBanks {
        loops,
        ..CarBanks::default()
    });
    let drive = |inside| CarInput {
        whine: (200.0 / 128.0, 1.5),
        kerb: (0.4, 0.7),
        inside,
        ..car(3000.0)
    };
    let levels = |cs: &[Command]| -> Vec<(usize, f32, f32)> {
        let of = |c: &Command| match *c {
            Command::Start { voice, left, pitch, .. } | Command::Set { voice, left, pitch, .. } => Some((voice, left, pitch)),
            _ => None,
        };
        cs.iter().filter_map(of).collect()
    };
    let near = |a: (usize, f32, f32), b: (usize, f32, f32)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-5 && (a.2 - b.2).abs() < 1e-5;
    let side = CENTER_PAN * LOOP_SFX;
    let a = levels(&p.frame(Some(&drive(false))));
    assert_eq!(a.len(), 2, "no dirt: {a:?}");
    // (the byte is past 128: louder than its mix)
    assert!(near(a[0], (7, ENGINE_MIX * 200.0 / 128.0 * side, 0.75)), "{a:?}");
    assert!(near(a[1], (8, 0.4 * side, 0.7)), "{a:?}");
    let b = levels(&p.frame(Some(&drive(true))));
    assert!(near(b[0], (7, 0.75 * 200.0 / 128.0 * side, 0.75)), "the inside view's mix: {b:?}");
    assert_eq!(b[1], a[1], "the tires have none");
    // off the kerb: its tone's own release; a pause stops the rest
    let off = CarInput {
        kerb: (0.0, 0.0),
        ..drive(false)
    };
    let c = p.frame(Some(&off));
    assert!(c.contains(&Command::Release { voice: 8, seconds: 0.1 }), "{c:?}");
    assert_eq!(p.frame(None), vec![Command::Stop { voice: 7 }]);
}

/// GT4's cars: each wheel its own squeal, on its own side; GT2's one squeal does not play, and the other way round.
#[test]
fn every_wheel_of_a_gt4_car_squeals_on_its_own() {
    let squeal = crate::bank::Effect { volume: 9030, pitch: 2418, samples: vec![0i16; 28].into(), loop_start: Some(0) };
    let banks = |skid| CarBanks { squeal: Some(squeal.clone()), skid, ..CarBanks::default() };
    let slide = |side| crate::Slide { on: true, side, ..crate::Slide::default() };
    let mut c = car(3000.0);
    c.squeal = 1.0;
    c.slides = [slide(0.0), slide(6.0), slide(4.0), slide(4.0)];
    let mut p = EnginePlayer::new(banks(Skid::Gt4));
    let heard = |cs: &[Command]| -> Vec<(usize, f32, f32, f32)> {
        let of = |c: &Command| match *c {
            Command::Start { voice, left, right, pitch, .. } | Command::Set { voice, left, right, pitch } => {
                Some((voice, left, right, pitch))
            }
            _ => None,
        };
        cs.iter().filter_map(of).collect()
    };
    let first = p.frame(Some(&c));
    assert!(first.iter().all(|c| matches!(c, Command::Start { .. })), "{first:?}");
    let a = heard(&p.frame(Some(&c)));
    assert_eq!(a.iter().map(|v| v.0).collect::<Vec<_>>(), [SKID_VOICES[1], SKID_VOICES[2], SKID_VOICES[3]]);
    // the one that slides more is louder and higher; the left one is more to the left
    assert!(a[0].2 > a[2].2 && a[0].3 > a[2].3, "{a:?}");
    assert!(a[1].1 > a[1].2 && a[2].2 > a[2].1 && (a[1].1 - a[2].2).abs() < 1e-6 && a[1].3 == a[2].3, "{a:?}");
    assert!((heard(&first)[2].3 - LATE * a[2].3).abs() < 1e-6, "a right wheel starts late");
    // against the engine at full throttle: GT4's level of a wheel that slides 4 m/s to its side
    let want = EXHAUST_MIX * CENTER_PAN * Skid::Gt4.level(&c.slides[2], View::Behind, 9030.0 / 16384.0);
    assert!((a[1].1.hypot(a[1].2) - want * std::f32::consts::SQRT_2).abs() < 1e-4, "{a:?} {want}");
    c.slides[1] = slide(0.0);
    let off = p.frame(Some(&c));
    assert!(off.contains(&Command::Release { voice: SKID_VOICES[1], seconds: SQUEAL_RELEASE_S }), "{off:?}");
    assert_eq!(p.frame(None), [2, 3].map(|w| Command::Stop { voice: SKID_VOICES[w] }));
    // GT2's: the one voice, whatever the wheels do
    let b = heard(&EnginePlayer::new(banks(Skid::Still)).frame(Some(&c)));
    assert_eq!(b.iter().map(|v| v.0).collect::<Vec<_>>(), [SQUEAL_VOICE]);
}

/// A wheel keeps its one voice as it goes from the road over the curb onto the grass.
#[test]
fn a_wheel_of_a_gt3_car_plays_what_is_under_it() {
    let loop_ = |n: usize| Some(crate::bank::Effect { volume: 0x4000, pitch: 4096, samples: vec![0i16; n].into(), loop_start: Some(0) });
    let own = crate::own::Own { title: Skid::Gt3, rumble: loop_(56), loose: loop_(84), ..Default::default() };
    let banks = CarBanks { squeal: loop_(28), skid: Skid::Gt3, own: Some(std::sync::Arc::new(own)), ..CarBanks::default() };
    let mut p = EnginePlayer::new(banks);
    let mut c = car(3000.0);
    let mut on = |surface, side| {
        let s = crate::Slide { on: surface == 0, surface, side, down: true, rim: 30.0, hub: 30.0, load: 3000.0, ..crate::Slide::default() };
        c.slides = [s, Default::default(), Default::default(), Default::default()];
        p.frame(Some(&c))
    };
    let started = |cs: &[Command]| match cs {
        [Command::Start { voice: SQUEAL_VOICE, source: Source::Samples { data, .. }, left, right, .. }] if left > right => Some(data.len()),
        _ => None,
    };
    assert_eq!(started(&on(0, 8.0)), Some(28));
    assert_eq!(started(&on(1, 8.0)), Some(56));
    assert!(matches!(on(1, 0.0).as_slice(), [Command::Set { voice: SQUEAL_VOICE, .. }]));
    assert_eq!(started(&on(3, 0.0)), Some(84));
    assert_eq!(on(0, 0.0), vec![Command::Release { voice: SQUEAL_VOICE, seconds: RELEASE_S }]);
}

/// The road and the wind start with the speed, the cabin's rush with the inside view, and all stop with the car.
#[test]
fn the_road_and_the_wind_of_a_gt4_car() {
    let loop_ = || Some(crate::bank::Effect { volume: 0x4000, pitch: 4096, samples: vec![0i16; 28].into(), loop_start: Some(0) });
    let own = crate::own::Own { title: Skid::Gt4, road: loop_(), cabin: loop_(), wind: Some(bank()), ..Default::default() };
    let mut p = EnginePlayer::new(CarBanks { own: Some(std::sync::Arc::new(own)), ..CarBanks::default() });
    let drive = |v: f32, inside| CarInput {
        rush: Some(crate::Rush { speed: v, draft: 0.0, tire_width: [0.2; 2] }),
        slides: [crate::Slide { down: true, rim: v, hub: v, ..Default::default() }; 4],
        inside,
        ..car(3000.0)
    };
    let voices = |cs: Vec<Command>| -> Vec<usize> {
        let of = |c: &Command| if let Command::Start { voice, .. } | Command::Set { voice, .. } = c { Some(*voice) } else { None };
        cs.iter().filter_map(of).collect()
    };
    assert!(p.frame(Some(&drive(0.0, false))).is_empty(), "standing");
    // (2,500 rpm is between two recordings)
    assert_eq!(voices(p.frame(Some(&drive(30.0, false)))), [ROAD_VOICE, WIND_VOICES[0], WIND_VOICES[1]]);
    assert_eq!(voices(p.frame(Some(&drive(30.0, true)))), [ROAD_VOICE, CABIN_VOICE, WIND_VOICES[0], WIND_VOICES[1]]);
    let off = p.frame(Some(&drive(30.0, false)));
    assert!(off.contains(&Command::Release { voice: CABIN_VOICE, seconds: RELEASE_S }), "{off:?}");
    assert_eq!(p.frame(None), [WIND_VOICES[0], WIND_VOICES[1], ROAD_VOICE].map(|voice| Command::Stop { voice }));
}

#[test]
fn a_blow_off_plays_once_on_its_voice() {
    let banks = CarBanks {
        id: "t".into(),
        blow_off: Some(crate::bank::Effect {
            volume: 0x4000,
            pitch: 4096,
            samples: vec![0i16; 28].into(),
            loop_start: None,
        }),
        squeal: Some(crate::bank::Effect {
            // tone 11's own level (GT2's loop update does not apply it)
            volume: 12255,
            pitch: 1024,
            samples: vec![0i16; 28].into(),
            loop_start: None,
        }),
        ..CarBanks::default()
    };
    let mut p = EnginePlayer::new(banks);
    assert!(p.frame(Some(&car(3000.0))).is_empty());
    let mut c = car(3000.0);
    c.blow_off = Some(1.0);
    let a = p.frame(Some(&c));
    let [
        Command::Start {
            voice,
            left,
            source: Source::Samples { loop_start: None, .. },
            ..
        },
    ] = a.as_slice()
    else {
        panic!("{a:?}")
    };
    assert_eq!(*voice, BLOW_OFF_VOICE);
    assert!(
        matches!(a[0], Command::Start { reverb: false, .. }),
        "the blow-off's tone has no reverb flag"
    );
    assert!((left - CENTER_PAN).abs() < 1e-6);
    // GT3's and GT4's are as loud as the turbo was loaded, whatever GT2 makes of it
    let mut own = EnginePlayer::new(CarBanks { own: Some(Default::default()), ..p.banks().clone() });
    c.blow_load = 1.6;
    assert!(matches!(own.frame(Some(&c)).as_slice(), [Command::Start { left, .. }] if (left - 0.4 * CENTER_PAN).abs() < 1e-5));
    assert_eq!((crate::own::blow_off_level(0.8), crate::own::blow_off_level(9.0)), (0.0, 1.0));
    // the squeal loop starts with the slip, follows it, and stops at 0
    let mut c = car(3000.0);
    c.squeal = 0.5;
    let a = p.frame(Some(&c));
    assert!(
        matches!(
            a.as_slice(),
            [Command::Start {
                voice: SQUEAL_VOICE,
                reverb: false,
                source: Source::Samples {
                    loop_start: Some(0),
                    ..
                },
                ..
            }]
        ),
        "{a:?}"
    );
    c.squeal = 1.0;
    let a = p.frame(Some(&c));
    let [
        Command::Set {
            voice: SQUEAL_VOICE,
            left,
            right,
            ..
        },
    ] = a.as_slice()
    else {
        panic!("{a:?}")
    };
    // GT2's level: the centered pan x the SFX option's second pass; not the tone's own level
    assert!((left - CENTER_PAN * LOOP_SFX).abs() < 1e-6 && left == right);
    c.squeal = 0.0;
    assert_eq!(
        p.frame(Some(&c)),
        vec![Command::Release {
            voice: SQUEAL_VOICE,
            seconds: SQUEAL_RELEASE_S
        }]
    );
}
