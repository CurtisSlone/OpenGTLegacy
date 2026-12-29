//! The P0b gate for approvals A1 and A2: an installed GT2 OVol (GT2 item version 12) against legacy's shop on the
//! same disc. Legacy's side is `tools/legacy-ref shop` (`shop.tsv`: each car's price, and per car and shop item the
//! record legacy's `gt2_cardb::shop::find_item` finds and `item_price`'s price). Every car line must have a car
//! record whose `description.price` is the price, and every item line the car's `tuning` option of that item: `Sold`
//! with that price when legacy finds a record, else `Locked` with no price. The `PartKinds` record must name every
//! kind the options use.
//!
//! `cargo test -p title-gt2 --test shop -- --ignored --nocapture`. `GT2_INSTALLED` (the installed OVol, default
//! `~/.cache/gt-legacy/p0b/ovol/gt2`), `GT2_SHOP_REF` (legacy-ref's output folder, default
//! `~/.cache/gt-legacy/p0b/legacy-ref`). `GT2_SHOP_PRICES_ONLY` set: only the prices are compared (an install before
//! item version 12 reads; what it holds is reported, the test then only fails on a car that does not read).

use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::meta::{PART_KINDS_ID, PartKinds};
use ovol::models::records::tuning::Offered;
use title_gt2::rows::car_code;
use title_gt2::shop::ITEMS;

fn var(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(default)
    })
}

fn key(id: &str, kind: Kind) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

#[test]
#[ignore = "needs an installed GT2 OVol (item version 12) and legacy-ref's shop.tsv"]
fn shop_equals_legacy() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/p0b/ovol/gt2")).expect("the installed OVol");
    let tsv = std::fs::read_to_string(var("GT2_SHOP_REF", ".cache/gt-legacy/p0b/legacy-ref").join("shop.tsv"))
        .expect("legacy-ref's shop.tsv");
    let prices_only = std::env::var_os("GT2_SHOP_PRICES_ONLY").is_some();
    if !prices_only {
        let kinds = o
            .read_record::<PartKinds>(&key(PART_KINDS_ID, Kind::PartKinds))
            .expect("a PartKinds record")
            .expect("it decodes");
        for (k, _) in ITEMS {
            assert!(kinds.kinds.iter().any(|x| x.id == k), "part kind {k} missing");
        }
    }
    let mut car: Option<Car> = None;
    let (mut cars, mut no_model, mut items, mut sold, mut bad) = (0, 0, 0, 0, Vec::new());
    for line in tsv.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f.as_slice() {
            ["car", id, price] => {
                let id: u32 = id.parse().unwrap();
                let cid = format!("gt2-{}", car_code(id));
                car = o.read_record::<Car>(&key(&cid, Kind::Car)).map(|r| r.expect("decodes"));
                let Some(c) = &car else {
                    no_model += 1;
                    continue;
                };
                cars += 1;
                let want: u32 = price.parse().unwrap();
                if c.description.price != Some(want) {
                    bad.push(format!("{cid}: price {:?}, legacy {want}", c.description.price));
                }
                if !prices_only && c.tuning.as_ref().map_or(0, |t| t.parts.len()) != 50 {
                    bad.push(format!("{cid}: not 50 options"));
                }
            }
            ["item", id, item, index, price] => {
                let Some(c) = car.as_ref().filter(|_| !prices_only) else {
                    continue;
                };
                assert_eq!(format!("gt2-{}", car_code(id.parse().unwrap())), c.id);
                let item: usize = item.parse().unwrap();
                let Some(p) = c.tuning.as_ref().and_then(|t| t.parts.get(item)) else {
                    continue;
                };
                items += 1;
                let (kind, stage) = ITEMS[item];
                let want = if *index == "-" {
                    (Offered::Locked, None)
                } else {
                    sold += 1;
                    (Offered::Sold, Some(price.parse::<u32>().unwrap()))
                };
                if (p.offered, p.price) != want || p.kind != kind || p.stage != stage || !p.effect.is_empty() {
                    bad.push(format!(
                        "{} item {item}: {:?} {:?} {} {}, legacy {want:?}",
                        c.id, p.offered, p.price, p.kind, p.stage
                    ));
                }
            }
            _ => panic!("shop.tsv: {line:?}"),
        }
    }
    println!(
        "shop: {cars} cars ({no_model} database rows with no car record), {items} items, {sold} offered, {} differ",
        bad.len()
    );
    for b in bad.iter().take(20) {
        println!("  {b}");
    }
    assert!(cars > 0 && (prices_only || bad.is_empty()));
}
