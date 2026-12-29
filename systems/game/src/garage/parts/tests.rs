use super::*;

#[test]
fn no_modifiers_leave_the_spec() {
    let mut s = RaceSpec::default();
    fit(&mut s, &Totals::default());
    assert!(s == RaceSpec::default());
}

#[test]
fn modifiers_reach_the_spec() {
    let mut s = RaceSpec::default();
    s.body.weight.0 = 1200;
    // peak power +8%, rev response +10%, center of gravity -8 mm, weight -20.4 kg, grip +2%
    fit(&mut s, &"0:800,5:1000,14:-8000,16:-20400,17:200".parse().unwrap());
    let p = s.part_scales;
    assert_eq!((p.torque_high, p.torque_low, p.engine_inertia, p.cg_drop_um), (4424, 4096, 3724, 8000));
    assert_eq!((s.body.weight.0, s.tire_scales.grip, s.tire_scales.wear), (1180, 4178, 4096));
}

#[test]
fn a_car_s_parts_stay_inside_its_caps() {
    use cardb::race_spec::{Rpm10, Rpm100};
    let mut s = RaceSpec::default();
    s.body.weight.0 = 1200;
    let e = &mut s.engine;
    (e.idle, e.redline, e.rev_limit, e.curve_points) = (Rpm10(80), Rpm100(65), Rpm100(70), 4);
    for (i, (r, t)) in [(10, 1500), (40, 2200), (60, 1900), (70, 1400)].into_iter().enumerate() {
        (e.rpm_points[i], e.torque_points[i]) = (Rpm100(r), t);
    }
    let was = peak_power(&s).unwrap();
    // peak power +20%, torque everywhere +10%, weight -150 kg, grip +9%
    let with = |t: &str| {
        let mut x = s.clone();
        fit(&mut x, &t.parse().unwrap());
        x
    };
    let over = with("0:2000,2:1000,16:-150000,17:900");
    let gain = peak_power(&over).unwrap() / was;
    assert!((1.148..=1.1501).contains(&gain), "{gain}");
    assert_eq!((over.body.weight.0, over.tire_scales.grip), (1104, 4301));
    assert!(cap_used(&s, &"0:2000,2:1000,16:-150000,17:900".parse().unwrap()) > 1.5);
    assert!((cap_used(&s, &"16:-48000".parse().unwrap()) - 0.5).abs() < 0.01);
    assert_eq!(cap_used(&s, &Totals::default()), 0.0);
    // a bonus at high revs takes only the room the others leave: past the cap it does nothing, and costs nothing
    let full = with("2:1500");
    assert_eq!(with("2:1500,25:900").part_scales, full.part_scales);
    let some = with("2:1000,25:900").part_scales;
    assert!((some.torque_all - 4506).abs() <= 4, "{some:?}");
    assert!((some.torque_rev[2] - 4282).abs() <= 2, "{some:?}");
    assert_eq!(with("2:500,25:900").part_scales.torque_rev[2], 4465);
    // (and the page counts it whole, at whatever revs)
    let used = |t: &str| cap_used(&s, &t.parse().unwrap());
    assert!((used("24:750") - 0.5).abs() < 0.01 && (used("25:750") - used("23:750")).abs() < 1e-9);
    // inside them nothing is held back
    let inside = with("2:1000,16:-50000,17:300");
    let gain = peak_power(&inside).unwrap() / was;
    assert!((gain - 1.1).abs() < 0.002, "{was} {gain}");
    assert_eq!((inside.part_scales.torque_all, inside.body.weight.0), (4506, 1150));
}

/// The part kinds that roll are the shop's, stage by stage.
#[test]
fn rolling_kinds_are_shop_kinds() {
    let rolls = Item::all().filter(|i| career::parts::part_key(i.kind().id, i.stage()).is_some()).count();
    // every item but the racing modification
    assert_eq!(rolls, usize::from(ITEM_COUNT) - 1);
}
