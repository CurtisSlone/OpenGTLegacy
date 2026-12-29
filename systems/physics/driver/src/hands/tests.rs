use super::*;

/// A car pointing down the road of a wide ring whose speed is `v(t)`: how often it turns from forward to backward in
/// 8 s, and what it does then.
fn tries(slow: bool, v: impl Fn(f64) -> f64) -> (u32, Doing) {
    let road = super::super::road::tests::ring(400.0, 8.0);
    let (dt, mut me, mut n) = (1.0 / 30.0, Hands { doing: Doing::Forward(0.0, 0.0), ..Hands::default() }, 0);
    for k in 0..240 {
        let kin = Kin { on: v(f64::from(k) * dt), ..Kin::default() };
        let was = me.doing;
        doing(&mut me, &road, &Seen::default(), kin, &Wish::default(), 0, false, slow, dt);
        n += u32::from(matches!((was, me.doing), (Doing::Forward(..), Doing::Backward(..))));
    }
    (n, me.doing)
}

#[test]
fn a_slow_launch_goes_on_and_a_car_that_is_stuck_does_not() {
    // 0.55 m/s2, as the weakest car has it, also from rolling back
    for from in [0.0, -0.5] {
        assert_eq!(tries(true, |t| from + 0.55 * t), (0, Doing::Driving));
        assert!(tries(false, |t| from + 0.55 * t).0 > 0, "as it was without the rule");
    }
    // one that stands, or only rocks, is freed as any other
    assert_eq!(tries(true, |_| 0.0), tries(false, |_| 0.0));
    assert!(tries(true, |_| 0.0).0 > 0 && tries(true, |t| 0.3 * libm::sin(t * 9.0)).0 > 0);
}
