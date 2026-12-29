use super::super::data::PoolCar;
use super::*;

const T: &str = "version\t1\ntool\tmixed-cars\t2\ncar\tgt4-weak\t1.5\t0.7\ncourse\tgt4-hill\t12.8\n";

fn pool() -> Pool {
    let car = |id: &str| PoolCar {
        id: id.into(),
        root: Default::default(),
        title: "gt4".into(),
        maker: String::new(),
        name: id.into(),
        model: Vec::new(),
        layout: None,
        kind: None,
        year: None,
        pace: [Some(super::super::data::Pace([1.0, 1.0])); 2],
        estimated: false,
        tags: Vec::new(),
    };
    Pool { cars: vec![car("gt4-weak"), car("gt4-strong")], climbs: Climbs::parse(T).unwrap(), ..Pool::default() }
}

#[test]
fn the_shipped_file_reads() {
    let c = Climbs::parse(FILE).expect("data/climbs.tsv");
    assert!(c.cars.len() > 10 && c.courses.len() > 100, "{} cars, {} courses", c.cars.len(), c.courses.len());
    let modern = |car, course| c.gets_up(car, &[course], Profile::Modern);
    for car in ["gt4-hond0013", "gt4-hond0039", "gt4-ford0013"] {
        assert!(!modern(car, "gt4-assisi") && !modern(car, "gt3-r-smtnorth"), "{car}");
        assert!(modern(car, "gt2-highway"), "{car}");
    }
    // a one-speed car's pull is not read by this measure, and it climbs
    assert!(modern("gt4-toyt0008", "gt4-assisi") && modern("gt2-dvpgn", "gt4-assisi"));
    for bad in ["", "version\t2\n", "version\t1\ncar\tgt4-a\tx\t1\n", "version\t1\ncourse\tgt4-a\n"] {
        assert!(Climbs::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_car_is_left_out_where_it_cannot_climb_and_nowhere_else() {
    let pool = pool();
    let mut draws = 0;
    // (the first car with a pace)
    let mut field = |courses: &[&str], p: Profile| {
        let d = drawn(&pool, courses, p, |pool| {
            draws += 1;
            let c = pool.cars.iter().find(|c| c.pace[p as usize].is_some()).ok_or("none")?;
            Ok(Drawn { field: vec![Rival::car(&c.id, None)], notes: Vec::new() })
        });
        (super::super::words(&d.unwrap().field), std::mem::take(&mut draws))
    };
    assert_eq!(field(&["gt4-hill"], Profile::Modern), ("gt4-strong".into(), 2));
    // (a mod's copy of the course has the same field)
    assert_eq!(field(&["gt4-hill~mod"], Profile::Modern), ("gt4-strong".into(), 2));
    assert_eq!(field(&["gt4-flat", "gt4-hill"], Profile::Modern), ("gt4-strong".into(), 2));
    assert_eq!(field(&["gt4-hill"], Profile::Classic), ("gt4-weak".into(), 1));
    assert_eq!(field(&["gt4-flat"], Profile::Modern), ("gt4-weak".into(), 1));
    assert_eq!(field(&[], Profile::Modern), ("gt4-weak".into(), 1));
}

#[test]
fn a_field_of_nothing_else_stays() {
    let mut pool = pool();
    pool.cars.truncate(1);
    let d = drawn(&pool, &["gt4-hill"], Profile::Modern, |pool| {
        let c = pool.cars.iter().find(|c| c.pace[1].is_some()).ok_or("none")?;
        Ok(Drawn { field: vec![Rival::car(&c.id, None)], notes: Vec::new() })
    });
    assert_eq!(d.unwrap().field.len(), 1);
}
