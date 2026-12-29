//! GT Auto's wheels on the installed GT2: the shops' 180 wheels each have a picture whose
//! name gives the wheel's number; buying one costs 2,000 Cr., leaves the car's value and its race as they were, and
//! lasts through a save; the eight cars GT2 refuses are refused.
//!
//! `cargo test --release -p game --test wheels -- --ignored --nocapture`. `GT2_INSTALLED` (default
//! `~/.cache/gt-legacy/ovol/gt2`). It skips (with a message) when that is missing.

use std::path::PathBuf;

use game::garage::shop::{Refusal, Shop};
use game::garage::{Came, Garage, OwnedCar, file, wheels as line};
use cardb::ids::CarId;
use cardb::{build, setup, wheels};

fn root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let p = std::env::var_os("GT2_INSTALLED").map_or_else(|| home.join(".cache/gt-legacy/ovol/gt2"), PathBuf::from);
    if !p.exists() {
        eprintln!("SKIP: {} missing", p.display());
        return None;
    }
    Some(p)
}

#[test]
#[ignore = "needs the installed GT2 OVol"]
fn every_wheel_sold_has_its_picture_and_fits() {
    let Some(root) = root() else { return };
    let shop = Shop::open(std::slice::from_ref(&root)).unwrap();
    let o = ovol::io::Ovol::shared(&root).unwrap();
    let pictures = draw::wheels::gt2_wheels(&o).unwrap();
    let sold = wheels::sold(shop.rows());
    assert_eq!((pictures.len(), sold.len()), (192, 180));
    for w in &sold {
        let key = wheels::key_of(w.id).unwrap().to_string();
        let (_, hub) = pictures.iter().find(|(k, _)| *k == key).unwrap_or_else(|| panic!("{key}: no picture"));
        assert_eq!(hub.code, w.id, "{key}");
        assert!(draw::wheels::hub_of(&o, w.id | 2 << 8).unwrap().is_some());
    }

    let mut g = Garage::default();
    let code = shop.rows().cars.iter().map(|r| CarId(r.id)).find(|c| c.code().is_some() && !wheels::refuses(c.0));
    let code = code.unwrap();
    let car = |code: CarId| OwnedCar::stock(&format!("gt2-{}", code.code().unwrap()), Came::Bought);
    g.cars.push(car(code));
    g.current = Some(0);
    let spec = |g: &Garage| {
        let t = setup::decode(&shop.setup(&g.cars[0]).unwrap());
        build::race_spec(shop.rows(), &t).unwrap().0
    };
    let (value, before) = (g.cars[0].value, spec(&g));
    g.progress.credits = wheels::PRICE - 1;
    assert!(matches!(g.buy_wheel(&shop, 0, sold[7].id), Err(Refusal::Credits { .. })));
    assert_eq!(g.cars[0].setup, None, "nothing changed");
    g.progress.credits = 2 * wheels::PRICE + 5;
    assert_eq!(g.buy_wheel(&shop, 0, sold[7].id), Ok(wheels::PRICE));
    assert_eq!(g.cars[0].wheel(), Some(sold[7].id));
    assert!(matches!(g.buy_wheel(&shop, 0, sold[7].id), Err(Refusal::Owned(_))));
    assert_eq!(g.buy_wheel(&shop, 0, sold[90].id), Ok(wheels::PRICE));
    assert_eq!((g.progress.credits, g.cars[0].value), (5, value));
    assert_eq!(spec(&g), before, "a wheel changes the look only");
    let back = file::decode(&file::encode(&g)).unwrap();
    assert_eq!(back.cars[0].wheel(), Some(sold[90].id));
    assert_eq!(g.buy_wheel(&shop, 0, 0), Ok(0));
    assert_eq!((g.cars[0].wheel(), g.progress.credits), (None, 5));

    g.progress.credits = wheels::PRICE;
    g.cars[0] = car(CarId::from_code("gb0cn").unwrap());
    assert!(matches!(g.buy_wheel(&shop, 0, sold[0].id), Err(Refusal::NotOffered(_))));
    assert!(line::lines(&shop, &g, &g.cars[0]).is_empty());
}
