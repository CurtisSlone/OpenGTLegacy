use super::*;
use ovol::models::records::car::Description;

fn car(title: &str, id: &str, name: &str, year: Option<u16>, price: u32, kw: f64, kg: f64) -> CarEntry {
    CarEntry {
        root: 0,
        id: id.into(),
        title: title.into(),
        description: Description {
            names: vec![("en-US".into(), name.into())],
            maker: Some("honda".into()),
            year,
            price: Some(price),
            ..Description::default()
        },
        data_from: None,
        not_in_game: false,
        power_w: Some(kw * 1000.0),
        torque_nm: None,
        mass_kg: Some(kg),
        layout: None,
    }
}

#[test]
fn names_meet_across_titles() {
    assert_eq!(model_key("honda", "Honda NSX '93").as_deref(), Some("nsx"));
    assert_eq!(model_key("honda", "NSX `93").as_deref(), Some("nsx"));
    assert_eq!(model_key("alfa-romeo", "Alfa Romeo 155 2.5 V6 TI").as_deref(), Some("15525v6ti"));
    assert_eq!(model_key("mercedes-benz", "Mercedes SLK 230").as_deref(), Some("slk230"));
    assert_eq!(model_key("honda", "-"), None);
    assert_eq!((name_year("CR-X '91"), name_year("S2000 '\u{20}99"), name_year("'012")), (Some(1991), Some(1999), None));
}

#[test]
fn a_twin_first_then_the_middle_of_three() {
    let cars = [
        car("gt1", "gt1-nsx", "NSX '93", None, 0, 200.0, 1350.0),
        car("gt1", "gt1-odd", "Odd", None, 20_000, 100.0, 1000.0),
        car("gt2", "gt2-nsx", "Honda NSX '93", Some(1993), 91_250, 201.0, 1350.0),
        car("gt2", "gt2-nsx2", "Honda NSX '99", Some(1999), 99_999, 201.0, 1350.0),
        car("gt2", "gt2-a", "A", None, 10_000, 100.0, 1000.0),
        car("gt2", "gt2-b", "B", None, 31_000, 101.0, 1000.0),
        car("gt2", "gt2-c", "C", None, 20_000, 99.0, 1000.0),
    ];
    let p = computed(&cars);
    assert_eq!(p.len(), 2, "only the cars with no price of their own");
    assert_eq!(p["gt1-nsx"], Computed { price: 91_000, from: From::Twins(vec!["gt2-nsx".into()]) });
    // GT1's 20,000 is a number it gives its special cars, not a price
    assert_eq!(p["gt1-odd"].price, 20_000);
    let From::Similar(ids) = &p["gt1-odd"].from else { panic!("no twin") };
    assert_eq!(ids[0], "gt2-a");
    assert_eq!((round_price(172_640.0), round_price(5_849.0), round_price(0.0)), (173_000, 5_800, 0));
}
