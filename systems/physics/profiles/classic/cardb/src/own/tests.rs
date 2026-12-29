use super::*;

#[test]
fn ranges_move_with_the_car() {
    // a 100..140 range around 120, on a car that stands at 130
    assert_eq!(moved(130, [100, 140, 120], 40, 255), [110, 150]);
    // never past the bounds, and always holding the car's own value
    assert_eq!(moved(50, [100, 140, 130], 40, 255), [40, 60]);
    assert_eq!(moved(30, [100, 140, 130], 40, 255), [30, 40]);
    assert_eq!(scaled(50, 30, 20), 75);
    assert_eq!(scaled(50, 30, 0), 50);
    assert_eq!(spring(60, 60, 60), 60);
    assert!(spring(60, 100, 60) > 90);
}

#[test]
fn one_engine_kind_at_a_time() {
    let mut t = Tune::default();
    let k = |id: &str| kind_of(id).unwrap();
    put_stage(&mut t, k("turbo"), 2);
    put_stage(&mut t, k("intercooler"), 1);
    put_stage(&mut t, k("tires"), 7);
    assert_eq!(fitted(&t), [("intercooler", 1), ("tires", 7), ("turbo", 2)]);
    put_stage(&mut t, k("na_tune"), 1);
    assert_eq!(fitted(&t), [("na_tune", 1), ("tires", 7)]);
    put_stage(&mut t, k("turbo"), 1);
    assert_eq!(fitted(&t), [("tires", 7), ("turbo", 1)]);
    // stock tires back: nothing off took anything else with it
    put_stage(&mut t, k("tires"), 0);
    assert_eq!(fitted(&t), [("turbo", 1)]);
}
