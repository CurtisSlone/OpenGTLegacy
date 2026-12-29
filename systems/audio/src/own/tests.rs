use super::*;

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 2e-3, "{a} {b}");
}

fn effect() -> Option<Effect> {
    Some(Effect { volume: 0x4000, pitch: 4096, samples: vec![0i16; 28].into(), loop_start: Some(0) })
}

fn rolling(surface: u8, v: f32) -> Slide {
    Slide { surface, down: true, rim: v, hub: v, load: 3000.0, ..Slide::default() }
}

/// The titles' numbers (GT3's table in real units).
#[test]
fn the_curb_and_the_loose_ground_follow_the_titles_curves() {
    near(curb_volume(&rolling(1, 1.389)), 0.0);
    near(curb_volume(&rolling(1, 30.0)), 0.5 * (3000.0 / 2450.0 - 0.25));
    near(curb_volume(&Slide { load: 600.0, ..rolling(1, 30.0) }), 0.0);
    near(GT3_LOOSE.of(13.11, 0.0, RATIO), 0.3639);
    near(GT3_LOOSE.of(0.0, -0.439, RATIO), 0.1757);
    near(GT3_LOOSE.of(0.0, 0.2667, RATIO), 0.2);
    near(GT4_LOOSE.of(0.0, 0.2667, RATIO), 0.3);
    near(loose_volume(&GT3_LOOSE, &rolling(2, 25.0)), 0.5455 * (0.5 - 0.005556) + 0.07);
    near(loose_volume(&GT3_LOOSE, &rolling(2, 0.0)), 0.0);
    near(loose_pitch(&rolling(2, 0.0)), 0.5);
    near(LOOSE_PITCH.of(18.0, 0.0, RATIO), 1.5373);
}

/// The titles' numbers at 100 and 200 km/h, and nothing past an engine's full level.
#[test]
fn the_road_and_the_wind_rise_with_the_speed() {
    let at = |kmh: f32| Rush { speed: kmh * KMH, draft: 0.0, tire_width: [0.135, 0.355] };
    let own = |title| Own { title, ..Own::default() };
    let (three, four) = (own(Skid::Gt3), own(Skid::Gt4));
    near(three.wind(&at(100.0), View::Behind).0, 0.35 * 0.001 * 771.6 * 1.4);
    near(three.wind(&at(200.0), View::Behind).0, 0.5 * 1.4);
    near(four.wind(&at(100.0), View::Behind).0, 0.35 * 0.000_343 * 771.6 * 5.0 / 1.22);
    assert_eq!((three.wind(&at(450.0), View::Other).1, four.wind(&at(120.0), View::Other).1), (7500.0, 2500.0));
    assert_eq!((three.wind(&at(200.0), View::Inside).0, three.cabin(&at(200.0), View::Behind).0), (0.0, 0.0));
    near(three.cabin(&at(320.0), View::Inside).1, 1.5);
    near(three.wind(&Rush { draft: 1.0, ..at(200.0) }, View::Behind).0, 0.0);
    // two thin wheels at half and two wide ones at full
    let v = (150.0 * KMH / 100.0f32).powi(2);
    near(four.road(&[rolling(0, 150.0 * KMH); 4], &at(200.0), View::Behind).0, (2.0 * (0.25 + 1.0) * v * v).sqrt() * std::f32::consts::FRAC_1_SQRT_2 * VOLUME * GT4_ROAD);
    assert_eq!(four.road(&[rolling(2, 50.0); 4], &at(200.0), View::Behind).0, 0.0, "on grass");
    for o in [&three, &four] {
        for view in [View::Behind, View::Inside, View::Other, View::Outside] {
            let mut last = [0.0; 3];
            for kmh in 0..400 {
                let r = at(kmh as f32);
                let l = [o.road(&[rolling(0, r.speed); 4], &r, view).0, o.wind(&r, view).0, o.cabin(&r, view).0];
                assert!(l.iter().zip(last).all(|(a, b)| *a >= b && *a <= WIND_MOST), "{view:?} {kmh}: {l:?}");
                last = l;
            }
        }
    }
}

#[test]
fn a_crash_is_as_loud_as_the_hit() {
    let e = effect().unwrap();
    let crash = |title| Crash { wall: e.clone(), car: e.clone(), title };
    let wall = |v: f32| Hit { car: false, impact: v * 41.0 / 4096.0, push: 1300.0 * v };
    for title in [Skid::Still, Skid::Gt3, Skid::Gt4] {
        for view in [View::Behind, View::Inside] {
            let levels: Vec<f32> = (1..40).map(|v| crash(title).of(&wall(v as f32), view, 0.675).1).collect();
            assert!(levels.windows(2).all(|w| w[0] <= w[1]) && levels[0] > 0.05 && levels[38] <= 1.0, "{levels:?}");
        }
    }
    // GT2's: 4 m/s into a wall is about a third
    near(crash(Skid::Still).of(&wall(4.0), View::Behind, 0.675).1, 4.0 * 41.0 / 512.0 * LOOP_SFX * CRASH_LIFT);
    // GT3's inside the car: full from the softest hit it plays at all, 7.7 m/s
    near(crash(Skid::Gt3).of(&wall(7.8), View::Inside, 0.75).1, 1.0);
}

#[test]
fn a_wheel_plays_what_is_under_it() {
    for title in [Skid::Gt3, Skid::Gt4] {
        let own = Own { title, rumble: effect(), loose: effect(), dirt: effect(), ..Own::default() };
        let kind = |s: Slide| own.wheel(&s, View::Behind).map(|w| w.kind);
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7].map(|s| kind(rolling(s, 30.0))), [None, Some(1), Some(2), Some(2), Some(2), Some(3), None, None]);
        assert_eq!(kind(Slide { down: false, ..rolling(5, 30.0) }), None);
        assert_eq!(kind(rolling(1, 0.5)), None, "it stands");
        for view in [View::Behind, View::Inside, View::Other, View::Outside] {
            let mut last = 0.0;
            for v in 0..90 {
                let l = own.wheel(&rolling(3, v as f32), view).map_or(0.0, |w| w.level);
                assert!(l >= last && l <= 1.0, "{title:?} {view:?} {v}: {l}");
                last = l;
            }
        }
    }
}
