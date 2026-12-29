use super::super::engine::{engine_block, shown_power};
use super::super::race_spec::{BoostStage, Rpm10, Rpm100, Turbo};
use super::*;

/// A 7,000 rpm engine: torque peak at 4,000, power peak at 6,000.
fn engine(turbo: bool) -> RaceSpec {
    let mut s = RaceSpec::default();
    let e = &mut s.engine;
    e.idle = Rpm10(80);
    e.redline = Rpm100(65);
    e.rev_limit = Rpm100(70);
    e.curve_points = 7;
    for (i, (r, t)) in [(10, 1500), (20, 1900), (30, 2100), (40, 2200), (50, 2100), (60, 1900), (70, 1400)]
        .into_iter()
        .enumerate()
    {
        e.rpm_points[i] = Rpm100(r);
        e.torque_points[i] = t;
    }
    e.drag_kgfm = 3;
    if turbo {
        e.turbo = Turbo {
            gauge_max_x10: 12,
            stages: [
                BoostStage { rpm: Rpm100(35), boost_x10: 8, b_x10: 10, kind: 0 },
                BoostStage::default(),
            ],
        };
    }
    s
}

fn with(turbo: bool, f: impl FnOnce(&mut PartScales)) -> RaceSpec {
    let mut s = engine(turbo);
    let mut p = PartScales::NEUTRAL;
    f(&mut p);
    s.fit_parts(p, 0);
    s
}

#[test]
fn neutral_scales_change_nothing() {
    for t in [false, true] {
        let (a, b) = (engine(t), with(t, |_| ()));
        assert_eq!(engine_block(&a), engine_block(&b));
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
    }
}

#[test]
fn low_and_high_torque_act_on_their_side_of_the_torque_peak() {
    let base = engine_block(&engine(false)).torque;
    let low = engine_block(&with(false, |p| p.torque_low = 4301)).torque;
    let high = engine_block(&with(false, |p| p.torque_high = 4301)).torque;
    assert!(low[1] > base[1] && low[3..] == base[3..], "{low:?}");
    assert!(high[5] > base[5] && high[..4] == base[..4], "{high:?}");
}

#[test]
fn torque_at_some_revs_acts_there_only() {
    for x in 0..=110 {
        let w = rev_windows(f64::from(x) / 100.0);
        assert!((w.iter().sum::<f64>() - 1.0).abs() < 1e-9 && w.iter().all(|w| (0.0..=1.0).contains(w)));
    }
    for turbo in [false, true] {
        let base = engine_block(&engine(turbo)).torque;
        // the points are at 1,000 to 7,000 rpm of 7,000
        for (k, on, off) in [(0, 0..2, 3..7), (1, 3..4, 0..2), (2, 5..7, 0..4)] {
            let t = engine_block(&with(turbo, |p| p.torque_rev[k] = 4506)).torque;
            assert!(on.clone().all(|i| t[i] > base[i] + base[i] / 12), "{k} {t:?} {base:?}");
            assert!(off.clone().all(|i| t[i] == base[i]), "{k} {t:?} {base:?}");
        }
    }
    // and its text says nothing of it when no part has it
    let text = format!("{:?}", PartScales::NEUTRAL);
    assert!(!text.contains("torque_rev") && !text.contains("roll_axle") && !text.contains("electronics"));
}

#[test]
fn the_band_moves_at_the_same_peak_power() {
    let a = shown_power(&engine(false));
    for d in [-500, 500] {
        let b = shown_power(&with(false, |p| p.band_rpm = d));
        assert!((b.power_ps - a.power_ps).abs() <= 4, "{} {}", a.power_ps, b.power_ps);
        // the peak sits between the curve's points, so its speed moves by about `d`
        let moved = i32::from(b.power_rpm) - i32::from(a.power_rpm);
        assert!((moved - d).abs() <= 250, "{moved} for {d}");
        assert_eq!((b.torque_x10 < a.torque_x10), d > 0);
    }
}

#[test]
fn a_higher_rev_limit_adds_no_power() {
    let a = shown_power(&engine(false));
    let s = with(false, |p| p.rev_limit_rpm = 500);
    let b = shown_power(&s);
    assert_eq!((b.rev_limit, b.power_ps), (a.rev_limit + 500, a.power_ps));
    let (x, y) = (engine_block(&s).omega, engine_block(&s).torque);
    assert!(x.windows(2).all(|w| w[0] < w[1]) && y[y.len() - 1] < y[y.len() - 2]);
}

#[test]
fn boost_raises_the_torque_under_boost_and_not_the_engine_without() {
    let (a, b) = (engine_block(&engine(true)), engine_block(&with(true, |p| p.boost = 4506)));
    let off = |e: &EngineBlock, i: usize| {
        let p = rpm_of(e.omega[i]).round() as i32;
        f64::from(e.torque[i]) * 4096.0 / f64::from(turbo_shape(&e.turbo, p, p).min(e.boost_max + 4096))
    };
    for i in 0..a.torque.len() {
        assert!(b.torque[i] >= a.torque[i]);
        assert!((off(&a, i) - off(&b, i)).abs() < 2.0, "{} {}", off(&a, i), off(&b, i));
    }
    assert!(b.torque[3] > a.torque[3] + a.torque[3] / 50);
}

#[test]
fn sooner_spool_gives_more_low_down_and_less_up_top() {
    let (a, b) = (engine_block(&engine(true)), engine_block(&with(true, |p| p.spool_rpm = -500)));
    assert!(b.torque[1] > a.torque[1] && b.torque[6] < a.torque[6]);
}

#[test]
fn the_turbo_scales_leave_an_engine_without_one() {
    let s = with(false, |p| (p.boost, p.spool_rpm, p.boost_rate) = (4506, -500, 5000));
    assert_eq!(engine_block(&engine(false)), engine_block(&s));
}

#[test]
fn parts_change_the_weight_once() {
    let mut s = engine(false);
    s.body.weight.0 = 1200;
    s.fit_parts(PartScales::NEUTRAL, -25);
    assert_eq!(s.body.weight.0, 1175);
}
