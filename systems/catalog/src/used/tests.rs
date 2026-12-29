use super::*;
use ovol::models::records::car::{CarKind, Description};

fn car(id: &str, name: &str, year: Option<u16>, price: u32, kind: CarKind) -> CarEntry {
    CarEntry {
        root: 0,
        id: id.into(),
        title: id.split('-').next().unwrap().into(),
        description: Description {
            names: vec![("en-US".to_string(), name.to_string())],
            maker: Some("honda".into()),
            price: Some(price),
            year,
            kind: Some(kind),
            ..Description::default()
        },
        data_from: None,
        not_in_game: false,
        power_w: Some(100_000.0),
        torque_nm: None,
        mass_kg: Some(1_000.0),
        layout: None,
    }
}

#[test]
fn the_share_a_year_keeps() {
    assert_eq!([1960, 1970, 1985, 1998, 2004].map(keeps), [0.72, 0.72, 0.35, 0.7, 0.7]);
    assert!((keeps(1991) - 0.4).abs() < 1e-9);
    assert!((keeps(1975) - 0.535).abs() < 1e-9);
}

#[test]
fn older_road_cars_of_the_other_titles() {
    use CarKind::{Race, Road};
    let cars = [
        car("gt2-a", "Honda Prelude '93", Some(1993), 5_800, Road),
        car("gt2-b", "Honda Civic '98", Some(1998), 9_000, Road),
        car("gt4-p", "Honda PRELUDE `93", Some(1993), 20_000, Road),
        car("gt4-n", "Honda NSX `90", Some(1990), 100_000, Road),
        car("gt4-s", "Honda S2000 `99", Some(1999), 30_000, Road),
        car("gt4-r", "Honda NSX Race `96", Some(1996), 900_000, Race),
        car("gt1-x", "Honda INTEGRA", None, 10_000, Road),
        car("gt3-y", "Honda BEAT", None, 10_000, Road),
        car("gt1-c", "Honda Concept Car", None, 10_000, Road),
    ];
    let none = HashMap::new();
    let o = older(&cars, &none, &HashSet::from(["gt2-a", "gt2-b"]));
    let got: Vec<_> = o.iter().map(|o| (o.id.as_str(), o.year, o.price.round() as u32)).collect();
    // the Prelude at GT2's price; the NSX at its year's share; GT1's year; GT3's without a year left out
    assert_eq!(got, [("gt4-p", 1993, 5_800), ("gt4-n", 1990, 35_000), ("gt1-x", 1997, 6_667)]);
    assert!(older(&cars, &none, &HashSet::new()).is_empty(), "no lots, no cars");
}

#[test]
fn a_lot_always_has_the_same_cars() {
    let o = Older {
        car: 0,
        id: "gt4-n".into(),
        year: 1990,
        price: 35_000.0,
    };
    let on: Vec<_> = (0..600).filter_map(|l| o.on(l)).collect();
    assert_eq!(on, (0..600).filter_map(|l| o.on(l)).collect::<Vec<_>>());
    assert!((160..=240).contains(&on.len()), "{} of 600", on.len());
    for c in &on {
        assert!((29_750..=40_250).contains(&c.price) && c.price % 10 == 0, "{c:?}");
        assert!((45_000_000..=135_000_000).contains(&c.mileage_m), "{c:?}");
    }
    // the more it has run, the less it costs
    let (low, high) = (on.iter().min_by_key(|c| c.mileage_m), on.iter().max_by_key(|c| c.mileage_m));
    assert!(low.unwrap().price > high.unwrap().price);
}
