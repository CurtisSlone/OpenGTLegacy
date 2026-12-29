//! GT2's shop row lookup (`80076480`) is written twice: the install's (`title_gt2::shop::Shop::find_item`, GT2's
//! exact binary search `80077D90` walked back to the car's first row) writes each car's `Car.tuning`, and the
//! garage's (`cardb::shop::item_row`, a `partition_point` on the owner) fits the part. This compares the two.
//!
//! * On the installed GT2 tables, every car and the generic car, every one of the 50 items: the same row. Ignored
//!   (needs the install): `cargo test -p cardb --test shop_lookups -- --ignored --nocapture`.
//!   `GT2_INSTALLED`: GT2's OVol (default `~/.cache/gt-legacy/ovol/gt2`).
//! * On a table that is not sorted by owner: the rows each one finds today, pinned. The two differ there: both can
//!   miss a car that is in the table, and each finds rows the other misses.

use std::path::PathBuf;

use cardb::shop::{Item, item_row};
use ovol::models::records::gt2_rows::{CarRows, DbMuffler};
use title_gt2::shop::{ITEMS, Shop};

fn var(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(default))
}

/// The two lookups' rows for one car and item, as the same type.
fn both(shop: &Shop, rows: &CarRows, car: u32, item: u8) -> (Option<usize>, Option<usize>) {
    let title = shop.find_item(car, item);
    let garage = Item::new(item).and_then(|i| item_row(rows, car, i)).map(usize::from);
    (title, garage)
}

#[test]
fn the_item_tables_name_the_same_kind_and_stage() {
    for (id, &(kind, stage)) in ITEMS.iter().enumerate() {
        let item = u8::try_from(id).ok().and_then(Item::new).expect("an item id");
        assert_eq!((item.kind().id, item.stage()), (kind, stage), "item {id}");
    }
}

#[test]
#[ignore = "needs an installed GT2 OVol"]
fn the_lookups_agree_on_the_installed_tables() {
    use ovol::io::Ovol;
    use ovol::models::container::{key::Key, kind::Kind};
    use ovol::models::records::gt2_classic::{CARS_ID, Gt2Classic};
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed GT2 OVol");
    let key = Key {
        id: CARS_ID.to_string(),
        kind: Kind::Gt2Classic.tag(),
        sub: 0,
    };
    let rows = o
        .read_record::<Gt2Classic>(&key)
        .expect("GT2's car rows")
        .expect("they decode")
        .cars
        .expect("car rows");
    let shop = Shop::new(&rows);
    let mut cars: Vec<u32> = rows.cars.iter().map(|c| c.id).collect();
    cars.push(cardb::CarId::GENERIC.0);
    // an id no table holds, below and above every car
    cars.extend([0, u32::MAX >> 2]);
    let (mut found, mut bad) = (0usize, Vec::new());
    for &car in &cars {
        for item in 0..50u8 {
            let (title, garage) = both(&shop, &rows, car, item);
            found += usize::from(title.is_some());
            if title != garage {
                bad.push(format!(
                    "car {car:#x} item {item}: install {title:?}, garage {garage:?}"
                ));
            }
        }
    }
    println!(
        "{} cars, {} car and item pairs, {found} with a row",
        cars.len(),
        cars.len() * 50
    );
    assert!(found > 0, "no item found a row");
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
}

fn muffler(owner: u32, stage: u8, price: u32) -> DbMuffler {
    DbMuffler {
        owner,
        stage,
        price,
        ..Default::default()
    }
}

#[test]
fn on_an_unsorted_table_the_lookups_differ() {
    // the muffler table, not sorted by owner: cars 5, 1, 9, 5, 3 and the generic car first
    let generic = cardb::CarId::GENERIC.0;
    let rows = CarRows {
        muffler: vec![
            muffler(generic, 3, 10),
            muffler(5, 1, 100),
            muffler(1, 1, 200),
            muffler(9, 1, 300),
            muffler(5, 2, 400),
            muffler(3, 1, 500),
        ],
        ..Default::default()
    };
    let shop = Shop::new(&rows);
    let item = |stage: u8| Item::of("muffler", stage).map(Item::id).expect("a muffler item");
    // (car, stage, the install's row, the garage's row), as each finds it today
    let want: [(u32, u8, Option<usize>, Option<usize>); 6] = [
        // car 5's stage 1 is row 1: GT2's search lands on row 4 and its walk back stops at row 3 (car 9), the
        // partition point finds no car 5 row either
        (5, 1, None, None),
        (5, 2, Some(4), None),
        (1, 1, Some(2), None),
        (9, 1, None, Some(3)),
        (3, 1, None, None),
        // the generic car's stage 3 (row 0), found by neither
        (5, 3, None, None),
    ];
    let mut got = Vec::new();
    for &(car, stage, _, _) in &want {
        let (title, garage) = both(&shop, &rows, car, item(stage));
        got.push((car, stage, title, garage));
    }
    assert_eq!(got, want);
}
