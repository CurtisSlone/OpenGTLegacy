use super::super::file;
use super::*;

#[test]
fn the_price_is_a_quarter_worn_by_the_distance_plus_a_quarter_of_the_parts() {
    // new, no parts: GT2's own quarter
    assert_eq!(sell_price(26_980, 0, 0), 6_745);
    assert_eq!(sell_price(26_983, 0, 0), 6_745);
    // 100,000 km halves it; further takes no more
    assert_eq!(sell_price(100_000, 50_000_000, 0), 18_750);
    assert_eq!(sell_price(100_000, 100_000_000, 0), 12_500);
    assert_eq!(sell_price(100_000, 900_000_000, 0), 12_500);
    assert_eq!(sell_price(100_000, u64::MAX, 0), 12_500);
    // the parts do not wear
    assert_eq!(sell_price(100_000, 100_000_000, 40_002), 22_500);
    assert!(sell_price(u32::MAX, 0, u64::MAX) > 0);
}

#[test]
fn a_prize_car_brings_at_most_one_payment() {
    let mut g = Garage::test(&["gt4-a", "gt4-a"]);
    g.cars[1].came = Came::Prize;
    let root = PathBuf::from("none");
    let get = |k: usize, price| g.quote(k, Some(price), Some(&root)).unwrap().get;
    assert_eq!((get(0, 7_500_000), get(1, 7_500_000)), (1_875_000, 500_000));
    assert_eq!((get(0, 2_000_000), get(1, 2_000_000), get(1, 100_000)), (500_000, 500_000, 25_000));
}

#[test]
fn a_sale_moves_the_current_car_and_saves() {
    let mut g = Garage::test(&["gt2-a", "gt2-b", "gt2-c"]);
    g.set_current(1).unwrap();
    assert_eq!(g.sell(2, 10).unwrap().id, "gt2-c");
    assert_eq!(g.current, Some(1), "a car after the current one");
    assert_eq!(g.sell(0, 10).unwrap().id, "gt2-a");
    assert_eq!(g.current, Some(0), "a car before it: the same car stays current");
    assert_eq!(g.current_car().unwrap().id, "gt2-b");
    g.sell(0, 10).unwrap();
    assert_eq!((g.current, g.cars.len(), g.progress.credits), (None, 0, 10_030));
    assert!(g.sell(0, 10).is_err());
    assert_eq!(g.progress.credits, 10_030, "a refused sale pays nothing");
    assert!(g.sold_imports.is_empty());
    assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
}

/// Importing a save again does not bring back a car of it that was sold (it would be free money).
#[test]
fn a_sold_import_does_not_come_back() {
    let mut save = Garage::test(&["gt2-a", "gt2-a", "gt2-b"]);
    for c in &mut save.cars {
        c.came = Came::Imported;
        c.color = Some(7);
    }
    let mut g = Garage::default();
    assert_eq!(g.take_cars(&save), 3);
    g.sell(0, 1).unwrap();
    g.sell(1, 1).unwrap();
    let bytes = file::encode(&g);
    assert_eq!(bytes[4], 4, "an older build refuses the file");
    let mut g = file::decode(&bytes).unwrap();
    assert_eq!(g.sold_imports, [("gt2-a".into(), Some(7)), ("gt2-b".into(), Some(7))]);
    assert_eq!(g.take_cars(&save), 0);
    assert_eq!(g.cars.len(), 1);
    // a SOLD chunk in an older version's file is refused
    let mut old = bytes.clone();
    old[4] = 3;
    assert!(file::decode(&old).unwrap_err().contains("SOLD"));
}
