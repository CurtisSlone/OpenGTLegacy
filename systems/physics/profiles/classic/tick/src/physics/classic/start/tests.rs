use super::*;

/// A car's middle is its overhang behind its place and nothing to the side, whichever way the grid runs; on a grid along the
/// x axis that is GT2's own matrix.
#[test]
fn a_car_stands_behind_its_place() {
    let (g, z_low) = ([65_536, -300, -131_072], -9_339);
    let turn = |deg: f64| {
        let a = deg.to_radians();
        ((a.sin() * 4096.0).round() as i32, (a.cos() * 4096.0).round() as i32)
    };
    for deg in [0.0, 37.0, 45.0, 90.0, 137.0, 180.0, 226.0, 270.0, 315.0] {
        let (s, c) = turn(deg);
        let at = behind(g, s, c, z_low);
        let [x, z] = [at[0] - g[0], at[2] - g[2]].map(f64::from);
        let (s, c) = (f64::from(s) / 4096.0, f64::from(c) / 4096.0);
        assert!((x * s - z * c - f64::from(z_low << 4)).abs() < 64.0, "{deg}: {x} {z} ahead");
        assert!((x * c + z * s).abs() < 64.0, "{deg}: {x} {z} to the side");
        assert_eq!(at[1], g[1]);
    }
    for deg in [90.0, 270.0] {
        let (s, c) = turn(deg);
        let m = Transform {
            rotation: [[Q12(c), Q12(0), Q12(s)], [Q12(0), Q12(4096), Q12(0)], [Q12(-s), Q12(0), Q12(c)]],
            translation: Vec3 { x: CourseLen(g[0]), y: CourseLen(g[1]), z: CourseLen(g[2]) },
        };
        assert_eq!(render::apply_lv(&m, [0, 0, z_low << 4]), behind(g, s, c, z_low));
    }
}

/// From `80012CD4` (no capture of a two-player battle: NoFixture): the handicap applies in race kind 0 only, to
/// the player it concerns (10 m a step), the other player 1 m behind the line, AI cars none.
#[test]
fn handicap_offsets_from_the_c() {
    assert_eq!(handicap_offset_m(0, 3, Some(0)), -30);
    assert_eq!(handicap_offset_m(0, 3, Some(1)), -1);
    assert_eq!(handicap_offset_m(0, -10, Some(1)), -100);
    assert_eq!(handicap_offset_m(0, -10, Some(0)), -1);
    assert_eq!(handicap_offset_m(0, 0, Some(0)), 0);
    assert_eq!(handicap_offset_m(0, 5, None), 0);
    assert_eq!(handicap_offset_m(1, 5, Some(0)), 0);
    assert_eq!(handicap_offset_m(3, 5, Some(0)), 0);
}
