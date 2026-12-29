use ovol::models::records::gt2_rows as r;

use super::*;

#[test]
fn the_dampers_read_back_as_written_and_sit_in_their_fields() {
    let mut su = r::DbSuspension::default();
    let mut n = 0u8;
    let mut next = || {
        n += 1;
        n
    };
    let d: [DamperRow; 4] = std::array::from_fn(|_| DamperRow {
        steps: next(),
        low: StepRange { min: next(), max: next(), default: next() },
        high: StepRange { min: next(), max: next(), default: next() },
    });
    set_dampers(&mut su, d);
    assert_eq!(dampers(&su), d);
    // bound front, rebound front, bound rear, rebound rear; steps, low, high
    assert_eq!((su.bound_f_steps, su.bound_f_lo_min, su.bound_f_hi_default), (1, 2, 7));
    assert_eq!((su.rebound_f_steps, su.rebound_f_lo_max, su.rebound_f_hi_min), (8, 10, 12));
    assert_eq!((su.bound_r_steps, su.bound_r_lo_default, su.bound_r_hi_max), (15, 18, 20));
    assert_eq!((su.rebound_r_steps, su.rebound_r_lo_min, su.rebound_r_hi_default), (22, 23, 28));
}

#[test]
fn the_stabilizers_read_back_as_written() {
    let mut su = r::DbSuspension::default();
    let s = [
        StabilizerRow { steps: 7, range: StepRange { min: 20, max: 200, default: 4 } },
        StabilizerRow::fixed(35),
    ];
    set_stabilizers(&mut su, s);
    assert_eq!(stabilizers(&su), s);
    assert_eq!((su.stab_steps_f, su.stab_min_f, su.stab_max_f, su.stab_default_f), (7, 20, 200, 4));
    assert_eq!((su.stab_steps_r, su.stab_min_r, su.stab_max_r, su.stab_default_r), (1, 35, 35, 1));
}

#[test]
fn the_curve_and_the_ratios_read_back_as_written() {
    let mut e = r::DbEngine::default();
    let c = EngineCurve {
        rpm: std::array::from_fn(|k| 10 + k as u8),
        torque: std::array::from_fn(|k| 1000 + k as u16),
    };
    c.put(&mut e);
    assert_eq!(EngineCurve::of(&e), c);
    assert_eq!((e.rpm0, e.rpm15, e.torque0, e.torque15), (10, 25, 1000, 1015));
    let mut g = r::DbGear::default();
    let slots: [u16; 8] = std::array::from_fn(|k| 3000 - 100 * k as u16);
    set_gear_ratios(&mut g, slots);
    assert_eq!(gear_ratios(&g), slots);
    assert_eq!((g.ratio0, g.ratio7), (3000, 2300));
}
