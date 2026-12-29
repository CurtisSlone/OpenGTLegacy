use super::*;

#[test]
fn a_wheels_slide_is_its_own() {
    let near = |s: Slide, side: f32, along: f32, ratio: f32| {
        assert!((s.side - side).abs() < 1e-3 && (s.along - along).abs() < 1e-3 && (s.ratio - ratio).abs() < 1e-3, "{s:?}");
    };
    // rolling, locked, spinning, sideways
    near(slide([20.0, 0.0, 20.0], 0.0), 0.0, 0.0, 0.0);
    near(slide([20.0, 0.0, 0.0], 0.0), 0.0, 20.0, 0.86);
    near(slide([30.0, 0.0, 40.0], 0.0), 0.0, -10.0, -0.25);
    near(slide([20.0, -4.0, 20.0], 0.0), 4.0, 0.0, 0.0);
    // locked while it goes backward is locked
    near(slide([-20.0, 0.0, 0.0], 0.0), 0.0, 20.0, 0.86);
    // steered along its way it does not slide
    let a = 0.3f32;
    near(slide([20.0 * a.cos(), -20.0 * a.sin(), 20.0], a), 0.0, 0.0, 0.0);
}

#[test]
fn the_slip_ratio_is_gt3s() {
    // locked and spinning at speed, half as much at a standstill, and nearly none when nothing moves
    assert_eq!((slip_ratio(40.0, 0.0, 40.0), slip_ratio(30.0, 40.0, 30.0)), (1.0, -0.25));
    assert_eq!((slip_ratio(0.0, 20.0, 0.0), slip_ratio(0.01, 0.0, 0.0)), (-0.5, 0.0));
    assert!((slip_ratio(0.0, 2.0, 0.0) + 0.18).abs() < 1e-6);
    // rolling backward against the rim counts once
    assert_eq!(slip_ratio(-30.0, 30.0, -30.0), -1.0);
}

/// Legacy's sound step (`gt2-world` `sound::step`) on the same wheels.
#[test]
fn the_tire_loops_are_gt2s_sums() {
    let l = tire_loops(&[(0, [100, 9]), (0, [255, 9]), (1, [80, 60]), (1, [40, 31])]);
    assert_eq!(l[0], TireLoop { level: 355 << 4, pitch: 4096 });
    assert_eq!(l[1], TireLoop { level: 120 << 6, pitch: ((91u32 << 7) / 2) as u16 });
    assert_eq!(l[2], TireLoop::default());
    // dirt has its own pitch factor; grass, sand and gravel are silent
    let l = tire_loops(&[(5, [200, 255]), (5, [200, 255]), (2, [255, 255]), (4, [255, 255])]);
    assert_eq!(l[2], TireLoop { level: 400 << 4, pitch: (((255u32 << 7) * 614) >> 12) as u16 });
    assert_eq!((l[0].level, l[1].level), (0, 0));
}
