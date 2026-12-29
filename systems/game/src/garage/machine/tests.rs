use super::*;

#[test]
fn a_quick_run_gives_the_kit_piece_once_and_it_is_saved() {
    let mut g = Garage::test(&["gt2-nr33n"]);
    assert_eq!(g.run400_part(12_001).unwrap(), None);
    assert!(g.run400_part(11_900).unwrap().is_some());
    assert_eq!((g.run400_part(11_000).unwrap(), g.loose.len()), (None, 1));
    assert_eq!(crate::garage::file::decode(&crate::garage::file::encode(&g)).unwrap(), g);
}

#[test]
fn a_car_keeps_its_best_of_each_run() {
    let mut g = Garage::test(&["gt2-nr33n"]);
    let r = |ms, top| MachineResult { ms, top };
    assert_eq!(g.keep_machine("gt2-nr33n", MachineTest::M400, r(13_500, 10_500)), (None, true));
    assert_eq!(g.keep_machine("gt2-nr33n", MachineTest::M400, r(13_600, 11_000)), (Some(r(13_500, 10_500)), false));
    assert_eq!(g.keep_machine("gt2-nr33n", MachineTest::M400, r(13_400, 10_000)), (Some(r(13_500, 10_500)), true));
    // the top speed run goes by the speed
    assert!(g.keep_machine("gt2-nr33n", MachineTest::TopSpeed, r(90_000, 15_000)).1);
    assert!(!g.keep_machine("gt2-nr33n", MachineTest::TopSpeed, r(80_000, 14_999)).1);
    assert!(g.keep_machine("gt2-nr33n", MachineTest::TopSpeed, r(95_000, 15_001)).1);
    let rows = rows(&g, true, Units::Us);
    let best: Vec<&str> = rows.iter().map(|r| r.best.as_str()).collect();
    assert_eq!(best, [&hud::text::race_time(Some(13_400)), "No run yet", "150.0 mph"]);
}
