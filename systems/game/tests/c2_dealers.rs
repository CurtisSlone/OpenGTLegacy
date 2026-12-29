//! C2: buying cars at the dealers, on the installed titles. The roots: `GTL_INSTALLED`,
//! else the shared install (`~/.cache/gt-legacy/ovol/gt1..gt4`).
//!
//! `cargo test --release -p game --test c2_dealers -- --ignored --nocapture --test-threads=1`.

use std::path::PathBuf;

use catalog::sale::{NotForSale, Sale};
use game::garage::{Garage, file};
use game::script::{Options, Run};
use game::{Game, GameState, Session};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::Car;

const TITLES: [&str; 4] = ["gt2", "gt1", "gt3", "gt4"];

fn roots() -> Vec<PathBuf> {
    let base = std::env::var_os("GTL_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol")
    });
    TITLES.iter().map(|t| base.join(t)).collect()
}

fn lineup() -> menu::dealers::Dealers {
    let mut d = menu::dealers::Dealers::new(roots());
    d.load();
    d
}

/// What is for sale: every GT2 car with a price at the price of its `Car` record and of GT2's own `DbCar` row (618
/// cars), the other titles' cars at their records' prices; each one a car the Arcade can start.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn c2_prices_are_the_installs() {
    let d = lineup();
    let l = d.lineup().expect("the dealers");
    let gt2 = Ovol::shared(&roots()[0]).expect("GT2's install");
    let rows = profile_classic::load::ClassicData::read(&gt2).expect("GT2's classic data").cars;
    let lists = game::arcade::Lists::read(&roots());
    let drivable: std::collections::BTreeSet<&str> = lists.cars.iter().map(|c| c.id.as_str()).collect();
    for (k, t) in TITLES.iter().enumerate() {
        let o = Ovol::shared(&roots()[k]).expect("an install");
        let (mut prices, mut why) = (Vec::new(), std::collections::BTreeMap::<String, u32>::new());
        let mut named = (0u32, 0u32);
        let mut ruled = 0;
        for c in l.cars.iter().filter(|c| c.title == *t) {
            let p = match c.sale {
                Sale::For(p) => p,
                Sale::Not(w) => {
                    *why.entry(format!("{w:?}")).or_default() += 1;
                    continue;
                }
            };
            let key = Key {
                id: c.id.clone(),
                kind: Kind::Car.tag(),
                sub: 0,
            };
            let rec = o.read_record::<Car>(&key).expect("a car record").expect("it reads");
            if c.priced.is_none() {
                assert_eq!(Some(p), rec.description.price, "{}", c.id);
            } else {
                assert!(*t == "gt1" || *t == "gt3", "{}: the rule prices only GT1's and GT3's", c.id);
                ruled += 1;
            }
            let track = [0, 1].map(|k| rec.spec.body.track_m[k]);
            assert!(!track.contains(&Some(0.0)), "{}: three wheels, which the presenter refuses", c.id);
            // each paint's kept number means that paint again
            let paints = &rec.visual.paints;
            for k in 0..paints.len() {
                let n = menu::paint::key(&c.id, paints, k).expect("a number");
                assert_eq!(menu::paint::find(&c.id, paints, n), Some(k), "{}: paint {k}", c.id);
                let unnamed = menu::paint::name(paints, k) == format!("Paint {}", k + 1);
                named.0 += 1;
                named.1 += u32::from(!unnamed);
            }
            assert!(drivable.contains(c.id.as_str()), "{}: the Arcade does not list it", c.id);
            if *t == "gt2" {
                let code = cardb::ids::CarId::from_code(&c.id[4..]).expect("a GT2 code").0;
                let row = cardb::build::car_row(&rows, code).expect("its DbCar row");
                assert_eq!(i64::from(p), i64::from(row.price), "{}", c.id);
            }
            prices.push(p);
        }
        prices.sort_unstable();
        println!(
            "{t}: {} for sale, {:?} to {:?} Cr., middle {:?}; not for sale {why:?}",
            prices.len(),
            prices.first(),
            prices.last(),
            prices.get(prices.len() / 2)
        );
        println!("{t}: {} paints on them, {} with a name; {ruled} priced by the rule", named.0, named.1);
        if *t == "gt2" {
            assert_eq!(prices.len(), 618, "GT2's priced cars");
        }
        assert!(!prices.is_empty(), "{t}");
    }
    for c in &l.cars {
        if matches!(c.maker.as_deref(), Some("jay-leno" | "nike")) {
            assert_eq!(c.sale, Sale::Not(NotForSale::Prize), "{}", c.id);
            println!("prize car: {} {}", c.id, c.name);
        }
    }
}

fn quiet(_: &str) {}

fn game_with(garage: Garage, store: &std::path::Path) -> Run {
    let session = Session {
        roots: roots(),
        skip_title: true,
        store: Some(store.to_path_buf()),
        garage,
        ..Default::default()
    };
    let layout = menu::Layout::from_json(include_str!("../../../assets/menu/gt-menu-v2.json")).expect("the layout");
    let o = Options {
        display_hz: 30,
        size: (1920, 1080),
        out: store.to_path_buf(),
    };
    Run::new(Game::new(session, layout), None, &o, quiet)
}

fn saved(store: &std::path::Path) -> Garage {
    assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)), "the writer");
    game::garage::load(store, 1).expect("the save reads").0.expect("a save")
}

/// The same purchase through the page (the controller) and the script's `garage buy`; a refusal on both leaves the
/// save's bytes; a car of each title bought, saved, loaded, made current and driven.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn c2_buy_save_load_and_drive() {
    let dir = std::env::temp_dir().join(format!("gtl-c2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    // one car of each title, not dear, with paints to pick from
    let d = lineup();
    let l = d.lineup().expect("the dealers");
    let picks: Vec<(String, u32, usize)> = TITLES
        .iter()
        .map(|t| {
            l.cars
                .iter()
                .filter(|c| c.title == *t)
                .filter_map(|c| Some((c.id.clone(), c.sale.price()?)))
                .filter(|(_, p)| (12_000..60_000).contains(p))
                .find_map(|(id, p)| {
                    let n = d.offer(&id).ok()?.1.len();
                    (n > 1).then_some((id, p, n))
                })
                .expect("a car with two paints")
        })
        .collect();
    println!("buying {picks:?}");
    let mut r = game_with(Garage::default(), &dir);
    let (id, price, _) = &picks[0];
    // refused, by the script and then by the page
    let before = file::encode(&r.game.garage);
    r.script(&format!("wait 0.2\ngarage buy {id} 2\nwait 0.2\nexpect cars 0\nexpect credits 10000\n")).unwrap();
    assert_eq!(file::encode(&r.game.garage), before, "a refused script purchase");
    r.script("connect 0\nmove 1140 300\nwait 0.1\nclick\nwait 0.6\nmove 700 500\nwait 0.1\nclick\nwait 0.5\n").unwrap();
    assert!(r.game.menu.dealers.is_open(), "the Dealerships page");
    r.script(&format!("screen car {id}\nwait 0.1\npad a\nwait 0.1\npad down\npad a\nwait 0.2\n")).unwrap();
    let step = r.game.menu.dealers.sheet.as_ref().map(|s| format!("{:?}", s.step)).unwrap_or_default();
    assert!(step.contains("Not enough credits"), "{step}");
    assert_eq!(file::encode(&r.game.garage), before, "a refused page purchase");
    assert!(!dir.join(file::FILE).exists(), "a refusal saves nothing");
    // enough: the second paint, bought on the page; the first car is the current car
    r.script(&format!(
        "pad b\ncareer credits {price}\npad a\nwait 0.1\npad rb\npad down\npad a\nwait 0.2\nexpect cars 1\n\
         expect credits 0\nexpect current {id}\nexpect last {id} {price} 1\npad a\nwait 0.1\n"
    ))
    .unwrap();
    assert!(r.game.menu.dealers.sheet.is_none(), "OK closes the sheet");
    let paints = d.offer(id).unwrap().1;
    assert_eq!(r.game.garage.cars[0].color, menu::paint::key(id, &paints, 1));
    assert_eq!(saved(&dir), r.game.garage);
    // the other titles' cars by the script's words, saved and loaded
    r.script("career credits 1000000\ncareer advance 3\n").unwrap();
    for (id2, p, n) in &picks[1..] {
        r.script(&format!("garage buy {id2} {n}\nwait 0.1\nexpect last {id2} {p} 4\nexpect current {id}\n")).unwrap();
        assert_eq!(saved(&dir), r.game.garage, "{id2}");
    }
    r.script("garage buy gt4-jay-0001\ngarage buy gt2-none\ngarage buy gt2-nr33n 99\n").unwrap();
    r.script("wait 0.1\nexpect cars 4\n").unwrap();
    // a GT2 race car comes with the tires GT2 gives it, saved with it
    let shop = game::garage::shop::Shop::open(&roots()).expect("the parts shop");
    let (race_car, n) = l
        .cars
        .iter()
        .filter(|c| c.title == "gt2" && c.sale.price().is_some())
        .find_map(|c| {
            let mut g = Garage::test(&[c.id.as_str()]);
            let n = g.give_included(&shop, 0).expect("the parts of a GT2 car");
            (n > 0).then(|| (c.id.clone(), n))
        })
        .expect("a GT2 race car for sale");
    println!("{race_car}: {n} parts come with it");
    r.script(&format!("career credits 5000000\ngarage buy {race_car}\nwait 0.1\nexpect cars 5\n")).unwrap();
    let last = r.game.garage.cars.last().expect("the race car");
    assert_eq!(last.parts.len(), n);
    assert!(last.setup.is_none() && last.owned_bits() != 0, "owned, with its stock set-up");
    assert_eq!(saved(&dir), r.game.garage, "{race_car}");
    // each loaded car made current and driven
    for (k, (id, _, _)) in picks.iter().enumerate() {
        use physics::PhysicsModel;
        let mut r = game_with(saved(&dir), &dir);
        r.script(&format!("wait 0.2\ngarage current {id}\nwait 0.1\nexpect current {id}\n")).unwrap();
        r.script("drive - current\nwait 1\n").unwrap();
        r.script("drive-key throttle down\nwait 8\n").unwrap();
        assert!(matches!(r.game.state, GameState::Race(_)), "{id}: {:?}", r.game.state);
        let race = r.game.race.as_ref().expect("a race");
        assert_eq!(race.draw.car_id.as_deref(), Some(id.as_str()));
        assert_eq!(race.draw.paint, r.game.garage.cars[k].color);
        let v = race.model.cars().first().expect("a car").speed;
        println!("{id}: driven, {v:.1} after 8 s of throttle");
        assert!(v.is_finite() && v > 5.0, "{id}: {v}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// C6: the used-car lots of the install: every row of all 60 is an installed car in a paint it has; then the page by
/// the controller: the tile, a maker, a car, bought at the lot's price in the row's paint, saved and loaded.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED), GT2 of item version 13"]
fn c6_the_used_lots_are_bought_from() {
    let mut d = lineup();
    let (mut rows, mut most, mut lowest) = (0, 0.0f64, f64::MAX);
    // the other titles' older cars (catalog::used): how many lots each is on
    let mut older = std::collections::BTreeMap::<String, u32>::new();
    for lot in 0..60 {
        let t = std::time::Instant::now();
        d.turn_lot(lot * 10 + 3);
        most = most.max(t.elapsed().as_secs_f64());
        d.open_used(lot * 10 + 3);
        let l = d.lineup().expect("the lot");
        l.check().expect("each car under one maker");
        let own = l.cars.iter().filter(|c| c.title == "gt2").count();
        assert!((205..=272).contains(&own), "lot {lot}: {own} GT2 cars");
        for (n, c) in l.cars.iter().enumerate() {
            let u = c.used.as_ref().expect("a used car");
            assert_eq!((u.row, u.mileage_m.is_some()), (n, n >= own), "GT2's rows first");
            if n >= own {
                assert!(!c.hidden && c.year.is_none_or(|y| y <= 1998), "{}", c.id);
                assert!(u.mileage_m.is_some_and(|m| (1_000_000..=180_000_000).contains(&m)), "{}", c.id);
                *older.entry(c.id.clone()).or_default() += 1;
            }
        }
        for c in &l.cars {
            let u = c.used.as_ref().expect("a used car");
            let paints = d.offer(&c.id).expect("an installed car").1;
            let k = menu::paint::find(&c.id, &paints, u.color.expect("a color")).expect("a paint of the car");
            assert_eq!(menu::paint::name(&paints, k), u.paint, "{}", c.id);
            assert!(c.maker.is_some() && c.power_w.is_some() && c.mass_kg.is_some(), "{}", c.id);
            let (new, price) = (c.worth.expect("a price new"), c.sale.price().expect("a used price"));
            // (an older car of another title can cost less than it would sell for: its cost is the most it brings)
            if c.title == "gt2" {
                lowest = lowest.min(f64::from(price) / f64::from(new));
            }
        }
        rows += own;
        d = {
            // (closed: an open page keeps its lot)
            d.apply(input::MenuAction::Back, input::Source::Keyboard);
            d
        };
    }
    println!("{rows} rows, a lot read in {most:.2} s at most, the lowest price {lowest:.2} of the new one");
    assert_eq!(rows, 14_271);
    for t in ["gt1", "gt3", "gt4"] {
        let v: Vec<u32> = older.iter().filter(|(id, _)| id.starts_with(t)).map(|(_, n)| *n).collect();
        println!("{t}: {} older cars, {} on a lot", v.len(), v.iter().sum::<u32>() / 60);
        assert!(v.len() > 40, "{t}");
    }
    assert!(lowest > 0.25, "a used car sells for a quarter of its price new");

    let dir = std::env::temp_dir().join(format!("gtl-c6-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let mut r = game_with(Garage::default(), &dir);
    // the lot of day 14, opened by its name; a row of it by the script, then one by the page
    d.open_used(14);
    let l = d.lineup().expect("the lot").clone();
    let (a, b) = (&l.cars[0], &l.cars[l.cars.len() / 2]);
    let price = |c: &menu::dealers::data::Car| c.sale.price().expect("a price");
    r.script(&format!("wait 0.2\ncareer day 14\ngarage buy-used 1\nwait 0.1\nexpect cars {}\n", u8::from(price(a) <= 10_000)))
        .unwrap();
    r.script("career credits 1000000\ngarage buy-used 1\ngarage buy-used 999\nwait 0.1\n").unwrap();
    let n = r.game.garage.cars.len();
    assert_eq!(r.game.garage.cars[n - 1].color, a.used.as_ref().and_then(|u| u.color));
    r.script("connect 0\nmove 1140 300\nwait 0.1\nclick\nwait 0.6\nmove 1450 500\nwait 0.1\nclick\nwait 0.5\n").unwrap();
    assert!(r.game.menu.dealers.is_open() && r.game.menu.dealers.is_used(), "the Used Cars page");
    r.script(&format!("screen car {}\nwait 0.1\n", b.id)).unwrap();
    let sel = r.game.menu.dealers.selected_car().expect("a car");
    let c = r.game.menu.dealers.lineup().expect("the lot").cars[sel].clone();
    assert_eq!(c.id, b.id);
    r.script("pad a\nwait 0.1\npad a\nwait 0.2\n").unwrap();
    r.script(&format!("expect cars {}\nexpect last {} {} 14\n", n + 1, c.id, price(&c))).unwrap();
    assert_eq!(r.game.garage.cars[n].color, c.used.and_then(|u| u.color));
    assert_eq!(saved(&dir), r.game.garage);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Garage's rows and the top bar show the power worked out from the parts, as GT Auto does: a GT2 and a GT4 car,
/// stock and with a part on.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_garage_shows_the_figures_with_the_parts() {
    let dir = std::env::temp_dir().join(format!("gtl-power-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let shop = game::garage::shop::Shop::open(&roots()).expect("the shop");
    for id in ["gt2-nr34n", "gt4-niss0069"] {
        let mut r = game_with(Garage::default(), &dir);
        r.script(&format!("wait 0.2\ncareer credits 9000000\ngarage buy {id}\nwait 0.1\n")).unwrap();
        let shown = |r: &Run| {
            let w = r.game.menu.garage.rows()[0].power_w.expect("a power");
            let f = shop.figures(&r.game.garage.cars[0]).expect("figures");
            assert_eq!(Some(w), f.power_w, "{id}");
            let kg = r.game.menu.garage.rows()[0].mass_kg.expect("a weight");
            assert_eq!(Some(kg), f.mass_kg, "{id}");
            // Arcade's GARAGE cars have the same ones
            let l = &game::garage::looks(&r.game.garage, Some(&shop))[0];
            assert_eq!((l.power_w, l.mass_kg), (Some(w), Some(kg)), "{id}");
            assert_eq!(l.curve.as_ref().map(|c| c.peak_w[0]), Some(w as f32), "{id}");
            let hp = menu::garage::power_text(w);
            assert!(r.game.top.car.1.starts_with(&hp), "{id}: {} for {hp}", r.game.top.car.1);
            (w, kg)
        };
        let (stock, heavy) = shown(&r);
        r.script("garage part roll SH muffler 1 fit\nwait 0.1\n").unwrap();
        let (with, _) = shown(&r);
        println!("{id}: {:.0} W stock, {:.0} W with a muffler", stock, with);
        assert!(with > stock, "{id}: {stock} to {with}");
        r.script("garage part roll SB weight_reduction 1 fit\nwait 0.1\n").unwrap();
        let (_, light) = shown(&r);
        println!("{id}: {heavy:.0} kg stock, {light:.0} kg with weight reduction 1");
        assert!(light < heavy, "{id}: {heavy} to {light} kg");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
