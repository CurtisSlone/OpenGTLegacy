use engine_core::units::W_PER_HP;

use super::*;

fn car(id: &str, name: &str, pace: f64) -> PoolCar {
    PoolCar {
        id: id.into(),
        root: Default::default(),
        title: "gt4".into(),
        maker: "nissan".into(),
        name: name.into(),
        model: super::super::data::model_words(name, "Nissan"),
        layout: None,
        kind: Some(CarKind::Road),
        year: Some(1985),
        pace: [Some(Pace([pace, pace])), None],
        estimated: false,
        tags: vec!["wagon".into()],
    }
}

fn raced(_: &PoolCar) -> Option<Raced> {
    Some(Raced { power_w: 200.0 * W_PER_HP, kg: 1000, turbo: false })
}

const T: [Option<Pace>; 5] = [Some(Pace([10.0, 10.0])); 5];

#[test]
fn five_different_cars_as_fast_as_the_listed_ones() {
    let names = ["Skyline GT-R", "Skyline GTS", "March", "Cube", "Primera", "Pulsar", "Skyline GT-R", "Stagea"];
    let mut cars: Vec<PoolCar> = names.iter().enumerate().map(|(k, n)| car(&format!("gt4-{k}"), n, 10.005)).collect();
    cars.push(car("gt4-slow", "Pao", 10.2));
    for seed in 0..50 {
        let f = draw(&cars, &Wants::default(), &T, Profile::Classic, seed, &mut raced);
        let mut got: Vec<usize> = f.iter().map(|k| k.expect("a car")).collect();
        assert_eq!(f, draw(&cars, &Wants::default(), &T, Profile::Classic, seed, &mut raced), "the same on one seed");
        assert!(got.iter().filter(|k| cars[**k].model[0] == "skyline").count() <= 1, "{got:?}");
        got.sort();
        got.dedup();
        assert_eq!(got.len(), 5);
        assert!(!got.contains(&8), "too slow");
    }
    // none raced on modern: GT2's own
    assert_eq!(draw(&cars, &Wants::default(), &T, Profile::Modern, 1, &mut raced), vec![None; 5]);
}

#[test]
fn a_short_pool_takes_the_family_then_gt2s_own() {
    let cars = vec![
        car("gt4-0", "Skyline GT-R", 10.0),
        car("gt3-0", "Skyline GT-R", 10.0),
        car("gt4-1", "Skyline GTS", 10.05),
        car("gt4-2", "March", 10.02),
    ];
    let f = draw(&cars, &Wants::default(), &T, Profile::Classic, 3, &mut raced);
    assert_eq!(f.iter().flatten().count(), 3, "{f:?}: one of the two of one name");
}

#[test]
fn what_is_not_known_stays_out() {
    let c = car("gt4-0", "Skyline", 10.0);
    let no = |c: &PoolCar, w: Wants| !w.admits(c);
    let years = Wants { years: Some((1980, 1989)), ..Wants::default() };
    assert!(years.admits(&c));
    assert!(no(&PoolCar { year: None, ..c.clone() }, years.clone()));
    assert!(no(&PoolCar { year: Some(1990), ..c.clone() }, years));
    assert!(no(&PoolCar { kind: None, ..c.clone() }, Wants { race: Some(false), ..Wants::default() }));
    let theme = |t: &str| Wants { theme: vec!["kcar".into(), t.into()], ..Wants::default() };
    assert!(theme("wagon").admits(&c) && no(&c, theme("open")));
    assert!(no(&PoolCar { tags: Vec::new(), ..c.clone() }, theme("wagon")));
    assert!(no(&c, Wants { race: Some(true), ..Wants::default() }));
    assert!(no(&c, Wants { drivetrain: Some("FR".into()), ..Wants::default() }));
    assert!(no(&c, Wants { makers: vec!["honda".into()], ..Wants::default() }));
    assert!(no(&c, Wants { but: Some(("nissan".into(), vec!["skyline".into()])), ..Wants::default() }));
    // a rally: a road car, or a race car made for rallies
    let w = Wants { rally_cars: true, ..Wants::default() };
    let race = PoolCar { kind: Some(CarKind::Race), ..c.clone() };
    assert!(w.admits(&c) && no(&race, w.clone()));
    assert!(w.admits(&PoolCar { tags: vec![RALLY.into()], ..race }));
    let r = Raced { power_w: 200.0 * W_PER_HP, kg: 1000, turbo: true };
    assert!(Wants { power_max_hp: Some(200), turbo: Some(true), ..Wants::default() }.admits_raced(&r));
    assert!(!Wants { power_max_hp: Some(199), ..Wants::default() }.admits_raced(&r));
    assert!(Wants { power_min_hp: Some(200), ..Wants::default() }.admits_raced(&r));
    assert!(!Wants { power_min_hp: Some(201), ..Wants::default() }.admits_raced(&r));
    assert!(!Wants { turbo: Some(false), ..Wants::default() }.admits_raced(&r));
}
