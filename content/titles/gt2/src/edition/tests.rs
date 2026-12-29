use super::*;
use ovol::models::records::gt2_rows::{DbChassis, DbTireSize, DbTiresFront};

/// Two cars with the same rows in other places, under other codes, are the same car; a change to a fitted row or
/// a row sold for it makes another.
#[test]
fn rows_without_code_or_place() {
    let key = |c: &str| rows::car_key(c).unwrap();
    let chassis = |owner, mass| DbChassis { owner, mass, ..DbChassis::default() };
    let tire = |owner, size| DbTiresFront { owner, size, ..DbTiresFront::default() };
    let size = |width| DbTireSize { width, ..DbTireSize::default() };
    let car = |id, chassis, tire| DbCar {
        id,
        part_chassis: chassis,
        part_tires_front: tire,
        price: 100,
        ..DbCar::default()
    };
    let (a, b) = (key("aaaan"), key("bbbbn"));
    let body = |owner, code: &str| DbRacingModify {
        owner,
        body_id: key(code) as i32,
        ..DbRacingModify::default()
    };
    let mut db = CarRows {
        cars: vec![car(a, 0, 0), car(b, 1, 1)],
        chassis: vec![chassis(a, 900), chassis(b, 900)],
        tires_front: vec![tire(a, 0), tire(b, 1)],
        tire_size: vec![size(20), size(20)],
        racing_modify: vec![body(a, "aaaar"), body(b, "bbbbr")],
        ..CarRows::default()
    };
    db.cars[1].part_racing_modify = 1;
    db.cars[1].maker = 9;
    db.cars[1].name_str = 70;
    let same = |db: &CarRows| own_rows(db, a).unwrap().unwrap() == own_rows(db, b).unwrap().unwrap();
    assert!(same(&db));
    let mut d = db.clone();
    d.chassis[1].mass = 901;
    assert!(!same(&d));
    let mut d = db.clone();
    d.chassis.push(chassis(b, 800));
    assert!(!same(&d));
    let mut d = db.clone();
    d.tire_size[1].width = 21;
    assert!(!same(&d));
    // what a dealer asks does not make it another car
    let mut d = db.clone();
    d.cars[1].price = 99;
    d.cars[1].year = 97;
    assert!(same(&d));
    assert!(own_rows(&db, key("ccccn")).unwrap().is_none());
    // a race body is its racing modification
    assert_eq!(spec_part(&db, "aaaar").unwrap(), spec_part(&db, "bbbbr").unwrap());
}

fn named(id: &str, name: &str, maker: Option<&str>) -> Car {
    Car {
        id: id.into(),
        description: ovol::models::records::car::Description {
            names: vec![("en-US".into(), name.into())],
            maker: maker.map(str::to_string),
            ..Default::default()
        },
        spec: Default::default(),
        rows: Vec::new(),
        tuning: None,
        engine_sound: None,
        visual: install::empty_visual(),
        paint_lighting: None,
        draw: None,
        facts: None,
        paint_swatches: None,
    }
}

#[test]
fn makers() {
    let mut k = Makers::new(&assets::repository_decided().unwrap());
    k.add("nr33n", &named("a", "Skyline GT-R", Some("nissan")));
    k.add("nr33s", &named("b", "Skyline GT-R V", Some("nissan")));
    k.add("zzzzr", &named("c", "Castrol A", Some("honda")));
    k.add("zzzzs", &named("d", "Castrol B", Some("toyota")));
    let m = |k: &Makers, car: &Car, code: &str, twin: Option<(&Car, &[String])>| k.of(car, code, twin).0;
    let none = named("x", "Panasonic Cup Car", Some("mazda"));
    let stock = named("x", "A car", Some("honda"));
    assert_eq!(m(&k, &named("x", "Mazda RX-7", None), "nr33n", None).as_deref(), Some("mazda"));
    assert_eq!(m(&k, &named("x", "Caterham 21", None), "xxxxn", None).as_deref(), Some("caterham"));
    let model = [String::from("paint"), String::from("spec")];
    assert_eq!(m(&k, &none, "zzzzn", Some((&stock, &model))).as_deref(), Some("honda"));
    let all = [String::from("model.day")];
    assert_eq!(m(&k, &none, "zzzzn", Some((&stock, &all))), None);
    assert_eq!(m(&k, &none, "nr33t", None).as_deref(), Some("nissan"));
    // a model's name stands for its maker once enough cars carry it, and only where they agree
    let sky = named("x", "Skyline Prototype", None);
    assert_eq!(m(&k, &sky, "np33n", None), None);
    k.add("nr34n", &named("e", "Skyline GT-R '99", Some("nissan")));
    k.add("t2tmr", &named("f", "Castrol C", Some("toyota")));
    assert_eq!(m(&k, &sky, "np33n", None).as_deref(), Some("nissan"));
    assert_eq!(m(&k, &named("x", "Castrol D", None), "yyyyn", None), None);
    // the disc's own maker column only when it is in use
    k.row_byte = true;
    assert_eq!(m(&k, &none, "zzzzn", None).as_deref(), Some("mazda"));
}
