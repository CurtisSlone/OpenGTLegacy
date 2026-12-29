use super::*;
use ovol::models::records::car::Paint;
use ovol::models::records::used_lots::{UsedLotCar, UsedRow};

#[test]
fn a_row_is_a_car_in_its_own_paint_at_its_own_price() {
    let car = |id: &str| Car {
        id: id.into(),
        title: "gt2".into(),
        name: id.into(),
        hidden: true,
        worth: Some(9_000),
        ..Car::default()
    };
    let of = |c: &str| UsedLotCar { car: c.into(), hidden: 0 };
    let row = |car, price, paint| UsedRow { car, price, paint };
    let lots = UsedLots {
        days_per_lot: 10,
        cars: vec![of("gt2-a"), of("gt2-gone"), of("gt2-b")],
        lots: vec![vec![], vec![row(2, 700, 1), row(1, 800, 0), row(0, 900, 0), row(2, 650, 0)]],
    };
    let mut reads = 0;
    let (cars, missing) = cars_of(&lots, 1, &[car("gt2-a"), car("gt2-b")], |_| {
        reads += 1;
        let p = |n: &str, c: &str| Paint { name: n.into(), code: c.into(), variant: 0 };
        Paints {
            list: vec![p("Red", "r"), p("Blue", "b")],
            chips: vec![[200, 0, 0], [0, 0, 200]],
        }
    });
    let chips: Vec<_> = cars.iter().map(|c| c.used.as_ref().unwrap().chip.unwrap()[0]).collect();
    assert_eq!(chips, [0, 200, 200]);
    let got: Vec<_> = cars
        .iter()
        .map(|c| {
            let u = c.used.clone().unwrap();
            (c.id.as_str(), c.sale.price().unwrap(), u.row, u.color.unwrap(), u.paint)
        })
        .collect();
    let (r, b) = (u32::from('r'), u32::from('b'));
    assert_eq!(
        got,
        [
            ("gt2-b", 700, 0, b, "Blue".to_string()),
            ("gt2-a", 900, 2, r, "Red".into()),
            ("gt2-b", 650, 3, r, "Red".into())
        ]
    );
    assert_eq!((missing, reads), (1, 2), "each car's paints are read once");
    assert!(cars.iter().all(|c| !c.hidden && c.worth == Some(9_000)));
    assert!(cars_of(&lots, 0, &[], |_| Paints::default()).0.is_empty());
}

/// The older cars follow the lot's own rows, each in a paint it has.
#[test]
fn the_older_cars_follow_the_lot() {
    let car = |id: &str| Car {
        id: id.into(),
        title: "gt4".into(),
        ..Car::default()
    };
    let cars = [car("gt4-a"), car("gt4-b"), car("gt4-c")];
    let older: Vec<Older> = (0..3)
        .map(|k| Older {
            car: k,
            id: cars[k].id.clone(),
            year: 1990,
            price: 10_000.0,
        })
        .collect();
    let paints = |_: &Car| Paints {
        list: ["x1", "x2"].map(|c| Paint { name: c.into(), code: c.into(), variant: 0 }).to_vec(),
        chips: Vec::new(),
    };
    let lots: Vec<_> = (0..30).map(|i| older_of(&older, i, 200, &cars, paints)).collect();
    assert!(lots.iter().any(|l| l.len() > 1) && lots.iter().any(|l| l.len() < 3));
    for l in &lots {
        for (n, c) in l.iter().enumerate() {
            let u = c.used.as_ref().unwrap();
            assert_eq!(u.row, 200 + n);
            assert!(u.color.unwrap() < 2 && u.mileage_m.unwrap() > 0 && u.chip.is_none());
            assert!((8_500..=11_500).contains(&c.sale.price().unwrap()));
        }
    }
    assert!(older_of(&older, 0, 0, &[], paints).is_empty());
}
