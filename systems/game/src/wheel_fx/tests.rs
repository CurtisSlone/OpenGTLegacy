use super::*;

fn car(surface: u8, intensity: u8, slip: f32, at: f32) -> CarIn {
    CarIn {
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        forward: [0.0, 0.0, 1.0],
        wheels: core::array::from_fn(|i| WheelIn {
            contact: [
                if i % 2 == 0 { -0.8 } else { 0.8 },
                0.0,
                at + if i < 2 { 1.3 } else { -1.3 },
            ],
            surface,
            intensity,
            slip,
        }),
    }
}

/// A car running at `speed` m/s along z for `ticks`, on `surface`.
fn run(surface: u8, intensity: u8, slip: f32, speed: f32, ticks: u32) -> WheelFx {
    let mut fx = WheelFx::default();
    for t in 0..ticks {
        fx.step(&[car(surface, intensity, slip, speed * DT * t as f32)]);
    }
    fx
}

#[test]
fn a_rolling_car_on_tarmac_makes_no_smoke_and_a_spinning_one_does() {
    assert!(run(0, 120, 0.02, 20.0, 60).is_empty());
    let fx = run(0, 0, 0.6, 2.0, 30);
    assert!(fx.len() > 40, "{}", fx.len());
    assert!(
        fx.shot()
            .iter()
            .all(|p| p.kind == PuffKind::Smoke && p.color == SMOKE_COLOR)
    );
    // GT2's own trigger alone
    assert!(!run(0, 130, 0.0, 20.0, 30).is_empty());
}

#[test]
fn dirt_raises_brownish_dust_at_speed_and_none_on_out_of_bounds() {
    let fx = run(5, 120, 0.0, 25.0, 60);
    assert!(fx.len() > 20, "{}", fx.len());
    assert!(fx.shot().iter().all(|p| p.kind == PuffKind::Dust));
    // brownish gray: red over green over blue, not far from gray
    let c = fx.shot()[0].color;
    assert!(c[0] > c[1] && c[1] > c[2] && c[0] - c[2] < 0.3, "{c:?}");
    assert!(run(6, 255, 1.0, 25.0, 30).is_empty());
    // grass raises less than dirt
    assert!(run(2, 120, 0.0, 25.0, 60).len() < fx.len());
}

/// [`run`] on a course with or without snow.
fn run_on(snow: bool, surface: u8, speed: f32, ticks: u32) -> WheelFx {
    let mut fx = WheelFx::new(snow);
    for t in 0..ticks {
        fx.step(&[car(surface, 120, 0.0, speed * DT * t as f32)]);
    }
    fx
}

#[test]
fn a_snow_course_sprays_white_snow_off_its_dirt_and_keeps_the_rest() {
    let snow = run_on(true, 5, 25.0, 60);
    let dirt = run_on(false, 5, 25.0, 60);
    // the same strength and rate as the dirt: as many puffs
    assert_eq!(snow.len(), dirt.len());
    assert!(snow.shot().iter().all(|p| p.kind == PuffKind::Snow));
    // near white, a little blue: blue over red, every channel light
    for p in snow.shot().iter() {
        let c = p.color;
        assert!(c.iter().all(|&x| x > 0.85) && c[2] >= c[0], "{c:?}");
    }
    // the dirt off a dirt course is the brownish-gray dust it was, puff for puff
    assert_eq!(dirt.shot(), run(5, 120, 0.0, 25.0, 60).shot());
    // the snow falls back instead of rising: its puffs sit lower than the dust's, and grow faster
    let mean = |fx: &WheelFx, f: fn(&Puff) -> f32| fx.shot().iter().map(f).sum::<f32>() / fx.len() as f32;
    assert!(mean(&snow, |p| p.at[1][1] - p.radius[1] * 0.5) < mean(&dirt, |p| p.at[1][1] - p.radius[1] * 0.5));
    // grass, gravel and tarmac on a snow course stay as they are
    assert_eq!(run_on(true, 2, 25.0, 60).shot(), run_on(false, 2, 25.0, 60).shot());
    assert_eq!(run_on(true, 3, 25.0, 60).shot(), run_on(false, 3, 25.0, 60).shot());
    assert_eq!(on_course(PuffKind::Smoke, 0, true), PuffKind::Smoke);
    assert_eq!(on_course(PuffKind::Dust, 4, true), PuffKind::Dust);
    assert_eq!(on_course(PuffKind::Dust, 5, true), PuffKind::Snow);
    assert_eq!(on_course(PuffKind::Dust, 5, false), PuffKind::Dust);
}

#[test]
fn the_same_ticks_give_the_same_puffs_and_the_pool_is_capped() {
    let a = run(5, 255, 1.0, 30.0, 200);
    let b = run(5, 255, 1.0, 30.0, 200);
    assert_eq!(a.shot(), b.shot());
    assert!(a.len() <= POOL);
    // eight cars sliding on dirt fill it, never past it
    let mut fx = WheelFx::default();
    for t in 0..120 {
        let cars: Vec<CarIn> = (0..8)
            .map(|k| car(5, 255, 1.0, 1.0 * t as f32 + k as f32 * 20.0))
            .collect();
        fx.step(&cars);
    }
    assert_eq!(fx.len(), POOL);
}

#[test]
fn a_puff_is_born_unseen_rises_grows_and_dies() {
    let mut fx = WheelFx::default();
    fx.step(&[car(0, 0, 1.0, 0.0)]);
    let born = fx.shot()[0];
    assert_eq!(born.cover[0], 0.0);
    assert!(born.cover[1] > 0.0);
    for t in 1..10 {
        fx.step(&[car(0, 0, 0.0, 0.0 + t as f32 * 0.0)]);
    }
    let old = fx.shot()[0];
    assert!(old.at[1][1] > born.at[1][1] && old.radius[1] > born.radius[1]);
    for _ in 0..60 {
        fx.step(&[car(0, 0, 0.0, 0.0)]);
    }
    assert!(fx.is_empty());
}

#[test]
fn holding_stops_the_blend_and_a_jump_clears_the_pool() {
    let mut fx = run(0, 0, 1.0, 2.0, 10);
    fx.hold();
    assert!(
        fx.shot()
            .iter()
            .all(|p| p.at[0] == p.at[1] && p.radius[0] == p.radius[1])
    );
    fx.step(&[car(0, 0, 0.0, 500.0)]);
    assert!(fx.is_empty());
}
