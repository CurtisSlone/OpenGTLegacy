use super::*;
use crate::bank::{Bank, Effect, Recording};
use crate::engine::{CENTER_PAN, LOOP_SFX, LOOP_VOICES, SQUEAL_VOICE};

/// At the origin, looking down -z.
const EAR: Ear = Ear { place: [0.0; 3], right: [1.0, 0.0, 0.0], velocity: [0.0; 3] };

fn at(m: f64) -> Heard {
    hear(&EAR, [0.0, 0.0, -m], [0.0; 3], false, false)
}

/// Legacy's `car_view` (gt2-world `sound/step.rs`) at whole meters, Q14.
fn legacy_volume(m: i32, opponent: bool, replay: bool) -> i32 {
    let scale = if !replay && opponent { 0x18000 } else { 0x80000 };
    let q = (scale / (m + 1)).min(0x4000);
    if q < 0x400 && opponent { 0 } else { q }
}

#[test]
fn the_distance_volume_is_gt2s() {
    for m in 0..600 {
        for (player, replay) in [(false, false), (false, true), (true, true), (true, false)] {
            let h = hear(&EAR, [f64::from(m), 0.0, 0.0], [0.0; 3], player, replay);
            let want = legacy_volume(m, !player, replay);
            assert!((h.level * 16384.0 - f64::from(want)).abs() < 1.0, "{m} m, {player} {replay}: {} {want}", h.level);
        }
    }
    // full within 5 m, gone past 95
    assert_eq!((at(5.0).level, at(95.0).level > 0.0, at(95.1).level), (1.0, true, 0.0));
    // the distance is GT2's, not the straight line
    assert_eq!(hear(&EAR, [8.0, 4.0, -20.0], [0.0; 3], false, false).distance, 25.0);
}

/// GT2's table `8008FEFC` is `16384 x sin(i / 127 x 90 deg)` (11657 at 64, its one center).
#[test]
fn the_pan_is_gt2s_equal_power_law() {
    let table = |i: i32| (f64::from(i) / 127.0 * std::f64::consts::FRAC_PI_2).sin() * 16384.0;
    assert_eq!(table(64).round(), 11657.0);
    for x in (-4096..=4096).step_by(64) {
        let pan = (((x + 4096) >> 1) * 127) >> 12;
        let [l, r] = pan_levels(f64::from(x) / 4096.0);
        // (GT2's 128 steps against the game's own with none)
        assert!((f64::from(l) * 16384.0 - table(127 - pan)).abs() < 210.0, "{x}");
        assert!((f64::from(r) * 16384.0 - table(pan)).abs() < 210.0, "{x}");
        assert!((l * l + r * r - 1.0).abs() < 1e-6);
    }
    assert!((pan_levels(0.0)[0] - CENTER_PAN).abs() < 0.01);
    assert_eq!(hear(&EAR, [9.0, 0.0, 0.0], [0.0; 3], false, false).pan, 1.0);
    assert_eq!(hear(&EAR, [-9.0, 0.0, 0.0], [0.0; 3], false, false).pan, -1.0);
}

/// Legacy's `sound_step` ratio: `((c + x) << 12) / (c + d)` in course units a frame.
#[test]
fn the_doppler_is_gt2s() {
    let c = 371_370i64;
    let units = |v: f64| (v / 30.0 * 65_536.0) as i64;
    for (ear, car) in [(0.0, 40.0), (0.0, -40.0), (60.0, 40.0), (30.0, -50.0), (-20.0, 10.0)] {
        // both along the line of sight, away from the ear positive
        let e = Ear { velocity: [0.0, 0.0, -ear], ..EAR };
        let h = hear(&e, [0.0, 0.0, -20.0], [0.0, 0.0, -car], false, false);
        let want = (((c + units(ear)) << 12) / (c + units(car))) as f64 / 4096.0;
        assert!((h.doppler - want).abs() < 0.001, "{ear} {car}: {} {want}", h.doppler);
    }
    // a car across the line of sight has none, nor any car for a camera faster than half the speed of sound
    assert_eq!(hear(&EAR, [0.0, 0.0, -20.0], [50.0, 0.0, 0.0], false, false).doppler, 1.0);
    let fast = Ear { velocity: [0.0, 0.0, -86.0], ..EAR };
    assert_eq!(hear(&fast, [0.0, 0.0, -20.0], [0.0; 3], false, false).doppler, 1.0);
    // on the listener's head
    assert_eq!(hear(&EAR, [0.0; 3], [50.0, 0.0, 0.0], false, false).doppler, 1.0);
}

fn rec() -> Bank {
    let r = Recording {
        ref_rpm: 4000,
        lo_rpm: 0,
        hi_rpm: i16::MAX,
        volume: 0x4000,
        pitch: 4096,
        samples: vec![0i16; 56].into(),
        loop_start: 28,
    };
    Bank { recordings: vec![r] }
}

fn tone(pitch: u32) -> Effect {
    Effect { volume: 0x4000, pitch, samples: vec![0i16; 28].into(), loop_start: Some(0) }
}

fn sounds() -> CarBanks {
    let l = Some(effects::LoopTone { effect: tone(4096), release_s: 0.3 });
    CarBanks {
        id: "t".into(),
        engine: Some(rec()),
        exhaust: Some(rec()),
        blow_off: Some(tone(4096)),
        squeal: Some(tone(1024)),
        loops: Some(std::sync::Arc::new([l.clone(), l.clone(), l])),
        ..CarBanks::default()
    }
}

fn car(z: f64) -> Option<FieldCar> {
    let engine = CarInput { rpm: 4000.0, load: 1.0, throttle: 1.0, ..CarInput::default() };
    Some(FieldCar { engine, place: [0.0, 0.0, -z], ..FieldCar::default() })
}

/// The last levels of every voice still playing after `n` ticks.
fn run(f: &mut Field, cars: &[Option<FieldCar>], ears: &[Ear], replay: bool, n: usize) -> Vec<(usize, f32, f32, f32)> {
    let mut on = std::collections::BTreeMap::new();
    for _ in 0..n {
        for c in f.frame(cars, ears, replay, 1.0) {
            match c {
                Command::Start { voice, left, right, pitch, .. } | Command::Set { voice, left, right, pitch } => {
                    on.insert(voice, (left, right, pitch));
                }
                Command::Stop { voice } | Command::Release { voice, .. } => {
                    on.remove(&voice);
                }
                _ => {}
            }
        }
    }
    on.into_iter().map(|(v, (l, r, p))| (v, l, r, p)).collect()
}

#[test]
fn the_nearest_cars_play_both_layers_and_the_others_one() {
    let mut f = Field::default();
    for k in 1..CARS {
        f.set(k, sounds());
    }
    let cars = [None, car(60.0), car(10.0), car(3.0), car(20.0), car(96.0)];
    let on = run(&mut f, &cars, &[EAR], false, 20);
    let voices = |k: usize| on.iter().filter(|v| split::of(v.0).is_some_and(|c| c.1 == k)).map(|v| split::of(v.0).unwrap().0).collect::<Vec<_>>();
    assert_eq!(voices(1), [3], "the fourth: the exhaust alone");
    assert!([2, 3, 4].iter().all(|&k| voices(k) == [1, 3]), "{on:?}");
    assert!(voices(5).is_empty() && voices(0).is_empty(), "out of range; the player's own");
    // GT2's level of an opponent's engine: the distance, the mix, 0.8, the pan
    let level = |k: usize, v: usize| on.iter().find(|o| o.0 == split::voice(v, k)).map_or(0.0, |o| o.1);
    let center = std::f32::consts::FRAC_1_SQRT_2;
    assert!((level(3, 3) - 0.8 * center).abs() < 1e-4 && (level(3, 1) - 0.4 * center).abs() < 1e-4);
    assert!((level(2, 3) - 6.0 / 11.0 * 0.8 * center).abs() < 1e-4);
    // a pause: everything stops, and starts again after it
    assert!(run(&mut f, &[], &[EAR], false, 1).is_empty());
    assert!(f.slots.iter().all(|s| s.here == 0.0));
    assert!(f.frame(&cars, &[EAR], false, 1.0).iter().any(|c| matches!(c, Command::Start { .. })));
}

#[test]
fn a_car_coming_into_range_fades_in() {
    let mut f = Field::default();
    f.set(1, sounds());
    assert!(f.frame(&[None, car(120.0)], &[EAR], false, 1.0).is_empty());
    let levels: Vec<f32> = (0..9)
        .map(|_| run(&mut f, &[None, car(90.0)], &[EAR], false, 1).iter().map(|v| v.1).fold(0.0, f32::max))
        .collect();
    assert!(levels[0] < levels[8] / 7.0 && levels.windows(2).all(|w| w[0] <= w[1]), "{levels:?}");
    assert_eq!(levels[7], levels[8]);
}

#[test]
fn the_whine_and_the_tires_loop_at_gt2s_levels() {
    let mut f = Field::default();
    f.set(1, sounds());
    let mut c = car(0.0);
    if let Some(c) = &mut c {
        c.engine.whine = (1.5, 1.5);
        c.loops = [(0.2, 1.0), (0.1, 0.8), (0.0, 1.0)];
    }
    let center = std::f32::consts::FRAC_1_SQRT_2;
    let on = run(&mut f, &[None, c], &[EAR], false, 9);
    let voice = |v: usize| on.iter().find(|o| o.0 == split::voice(v, 1)).map(|o| (o.1, o.3));
    let near = |a: Option<(f32, f32)>, l: f32, p: f32| a.is_some_and(|a| (a.0 - l).abs() < 1e-4 && (a.1 - p).abs() < 1e-4);
    assert!(near(voice(LOOP_VOICES[0]), 1.5 * 0.29999 * center * LOOP_SFX, 1.5), "{on:?}");
    assert!(near(voice(SQUEAL_VOICE), 0.2 * center * LOOP_SFX, 0.25), "{on:?}");
    assert!(near(voice(LOOP_VOICES[1]), 0.1 * center * LOOP_SFX, 0.8), "{on:?}");
    assert!(voice(LOOP_VOICES[2]).is_none());
    // a replay: the tires at three times the level, as the players' own
    let on = run(&mut f, &[None, c], &[EAR], true, 1);
    assert!(on.iter().any(|o| o.0 == split::voice(SQUEAL_VOICE, 1) && (o.1 - 0.6 * center * LOOP_SFX).abs() < 1e-4));
}

#[test]
fn split_screen_hears_a_car_from_its_nearest_view() {
    let far = Ear { place: [0.0, 0.0, 50.0], ..EAR };
    let c = FieldCar { place: [10.0, 0.0, 0.0], velocity: [30.0, 0.0, 0.0], ..FieldCar::default() };
    let alone = hear_all(&[EAR], &c, false).unwrap();
    let both = hear_all(&[far, EAR], &c, false).unwrap();
    assert_eq!((both.level, both.distance), (alone.level, alone.distance));
    assert_eq!((both.pan, both.doppler), (0.0, 1.0));
    assert!(alone.pan == 1.0 && alone.doppler < 1.0);
    assert!(hear_all(&[], &c, false).is_none());
}
