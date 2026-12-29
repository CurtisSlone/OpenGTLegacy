//! The P0a gate: GT2's parts shop on the garage against legacy's.
//!
//! * every car and item: offered or not, the price and the row it fits equal legacy's (`legacy-ref shop`'s
//!   `shop.tsv`);
//! * every purchase run of `legacy-ref fit` (`fit.tsv`: each item alone, full tunes, mixed runs of buying, fitting and
//!   putting stock back, on every car of GT2's database and on the fitted cars of saves): the set-up after every
//!   step, the body, the owned parts, the credits paid and the race spec equal;
//! * a tuned car is faster than the stock one in a classic and a modern free drive, and its recording replays EXACT;
//! * buying, fitting, saving and loading gives an equal career.
//!
//! `cargo test --release -p game --test parts -- --ignored --nocapture`. `GT2_INSTALLED` (default
//! `~/.cache/gt-legacy/ovol/gt2`), `GT2_SHOP_REF` (the folder of `shop.tsv`, default
//! `~/.cache/gt-legacy/p0b/legacy-ref`), `GT2_FIT_REF` (the folder of `fit.tsv`, default
//! `~/.cache/gt-legacy/p0a/legacy-ref`). It skips (with a message) when an input is missing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use game::garage::file;
use game::garage::parts::{Origin, Part};
use game::garage::shop::{Buy, Refusal, Shop};
use game::garage::{Came, Garage, OwnedCar};
use game::record::fnv1a;
use game::script::{Options, Run};
use game::{Game, Session};
use menu::Layout;
use cardb::shop::{Item, item_row};
use cardb::{build, setup};

fn path(var: &str, default: &str) -> Option<PathBuf> {
    let p = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(default)
    });
    if !p.exists() {
        eprintln!("SKIP: {} missing", p.display());
        return None;
    }
    Some(p)
}

fn gt2() -> Option<PathBuf> {
    path("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")
}

fn id_of(code: u32) -> String {
    game::race_draw::car_id(code).unwrap()
}

/// An item of `shop.tsv` and the row and price legacy finds for it.
type Line = (u8, Option<(u16, u32)>);

#[test]
#[ignore = "needs the installed GT2 OVol and legacy-ref's shop.tsv"]
fn every_offer_equals_legacy() {
    let (Some(root), Some(tsv)) = (gt2(), path("GT2_SHOP_REF", ".cache/gt-legacy/p0b/legacy-ref")) else {
        return;
    };
    let shop = Shop::open(&[root]).unwrap();
    let tsv = std::fs::read_to_string(tsv.join("shop.tsv")).unwrap();
    let mut cars: BTreeMap<u32, Vec<Line>> = BTreeMap::new();
    for l in tsv.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        if let ["item", car, item, row, price] = f.as_slice() {
            let want = (*row != "-").then(|| (row.parse().unwrap(), price.parse().unwrap()));
            cars.entry(car.parse().unwrap())
                .or_default()
                .push((item.parse().unwrap(), want));
        }
    }
    let (mut checked, mut offered, mut no_record, mut bad) = (0, 0, 0, Vec::new());
    for (code, items) in &cars {
        assert_eq!(items.len(), 50);
        let offers = match shop.offers(&id_of(*code)) {
            Ok(o) => Some(o),
            Err(_) => {
                no_record += 1;
                None
            }
        };
        for (i, want) in items {
            let item = Item::new(*i).unwrap();
            let row = item_row(shop.rows(), *code, item);
            let price = offers
                .as_ref()
                .map(|o| o.iter().find(|o| o.item == item).map(|o| o.price));
            if row != want.map(|w| w.0) || price.is_some_and(|p| p != want.map(|w| w.1)) {
                bad.push(format!("{} item {i}: row {row:?} price {price:?}, legacy {want:?}", id_of(*code)));
            }
            checked += 1;
            offered += usize::from(want.is_some());
        }
    }
    println!(
        "offers: {} cars ({no_record} with no car record), {checked} items, {offered} offered, {} differ",
        cars.len(),
        bad.len()
    );
    assert!(bad.is_empty(), "{:#?}", &bad[..bad.len().min(20)]);
    assert!(offered > 20_000);
}

/// The garage at a case's start: one car with legacy's set-up and owned parts, or a new one.
fn start(shop: &Shop, code: u32, setup: &str, owned: u64) -> Garage {
    let mut c = OwnedCar::stock(&id_of(code), Came::Test);
    c.value = Some(1_000);
    let mut g = Garage {
        cars: vec![c],
        current: Some(0),
        ..Garage::default()
    };
    g.progress.credits = 1 << 40;
    if setup == "-" {
        g.give_included(shop, 0).unwrap();
        assert_eq!(g.cars[0].owned_bits(), owned, "{}: the parts a new car has", g.cars[0].id);
    } else {
        g.cars[0].setup = Some(file::unhex(setup).unwrap().try_into().unwrap());
        for i in Item::all().filter(|i| owned & i.bit() != 0) {
            g.parts_made += 1;
            g.cars[0]
                .parts
                .push(Part::standard(g.parts_made, i, Origin::Gt2Save, None));
        }
    }
    g
}

fn step(g: &mut Garage, shop: &Shop, word: &str) -> Result<i64, Refusal> {
    let (op, n) = word.split_at(1);
    let n: u8 = n.parse().unwrap();
    let item = |n| Item::new(n).unwrap();
    match op {
        "b" => g.buy_part(shop, 0, item(n), Buy::Fit, 1),
        "o" => g.buy_part(shop, 0, item(n), Buy::Only, 1),
        "r" => g.buy_part(shop, 0, Item::RACING_MODIFICATION, Buy::Fit, n),
        "f" => g.fit_part(shop, 0, item(n)).map(|()| 0),
        "s" => g.fit_stock(shop, 0, item(n).kind()).map(|()| 0),
        _ => panic!("{word}"),
    }
}

#[test]
#[ignore = "needs the installed GT2 OVol and legacy-ref's fit.tsv"]
fn every_fitted_set_up_equals_legacy() {
    let (Some(root), Some(tsv)) = (gt2(), path("GT2_FIT_REF", ".cache/gt-legacy/p0a/legacy-ref/fit.tsv")) else {
        return;
    };
    let tsv = if tsv.is_dir() { tsv.join("fit.tsv") } else { tsv };
    let shop = Shop::open(&[root]).unwrap();
    let tsv = std::fs::read_to_string(tsv).unwrap();
    let (mut cases, mut saved, mut steps, mut no_record, mut bad) = (0, 0, 0, 0, Vec::new());
    for l in tsv.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let [name, code, setup0, owned0, words, body, owned, paid, after, marks, spec] = f.as_slice() else {
            panic!("{l:?}");
        };
        let code: u32 = code.parse().unwrap();
        if shop.offers(&id_of(code)).is_err() {
            no_record += 1;
            continue;
        }
        let mut g = start(&shop, code, setup0, u64::from_str_radix(owned0, 16).unwrap());
        let credits = g.progress.credits;
        let mut wrong = Vec::new();
        for (w, m) in words.split(',').zip(marks.split(',')).filter(|(w, _)| !w.is_empty()) {
            steps += 1;
            match step(&mut g, &shop, w) {
                Err(e) => wrong.push(format!("{w}: {e}")),
                Ok(_) => {
                    let s = shop.setup(&g.cars[0]).unwrap();
                    if format!("{:08x}", fnv1a(&s) as u32) != *m {
                        wrong.push(format!("{w}: set-up"));
                    }
                }
            }
        }
        let c = &g.cars[0];
        let s = shop.setup(c).unwrap();
        let body_id = id_of(body.parse().unwrap());
        // a save's car runs its body from the start; legacy's body column is the car's after the steps
        if words.contains('r') && c.body.as_deref().unwrap_or(&c.id) != body_id {
            wrong.push(format!("body {:?}, legacy {body_id}", c.body));
        }
        if format!("{:x}", c.owned_bits()) != *owned {
            wrong.push(format!("owned {:x}, legacy {owned}", c.owned_bits()));
        }
        let paid: i64 = paid.parse().unwrap();
        if (credits - g.progress.credits, c.value) != (paid, Some(1_000 + paid)) {
            wrong.push(format!("paid {}, legacy {paid}", credits - g.progress.credits));
        }
        if file::hex(&s) != *after {
            wrong.push("the set-up after".into());
        }
        let (r, _) = build::race_spec(shop.rows(), &setup::decode(&s)).unwrap();
        if format!("{:016x}", fnv1a(format!("{r:?}").as_bytes())) != *spec {
            wrong.push("the race spec".into());
        }
        // and the file keeps it
        if file::decode(&file::encode(&g)).as_ref() != Ok(&g) {
            wrong.push("the save file".into());
        }
        cases += 1;
        saved += usize::from(*setup0 != "-");
        if !wrong.is_empty() {
            bad.push(format!("{name}: {}", wrong.join("; ")));
        }
    }
    println!(
        "fit: {cases} cases ({saved} from saves; {no_record} left out, no car record), {steps} steps, {} differ",
        bad.len()
    );
    assert!(bad.is_empty(), "{:#?}", &bad[..bad.len().min(20)]);
    assert!(cases > 10_000);
}

fn quiet(_: &str) {}

fn run(root: PathBuf, garage: Garage, modern: bool, dir: Option<&std::path::Path>, script: &str) -> Run {
    let layout_text = include_str!("../../../assets/menu/gt-menu-v2.json");
    // (GT2's own turbos are sold where the engine's vendors are not)
    let mut controls = game::pad::Controls { engine_vendors: false, ..Default::default() };
    if modern {
        controls.physics = physics::PhysicsChoice::modern();
    }
    let session = Session {
        roots: vec![root],
        skip_title: true,
        controls,
        garage,
        ..Default::default()
    };
    let o = Options {
        display_hz: 60,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let layout = Layout::from_json(layout_text).unwrap();
    let mut r = Run::new(Game::new(session, layout), None, &o, quiet);
    if let Some(d) = dir {
        r.recorder = Some(game::record::Recorder::create(d, &r.game.session, layout_text, &[]).unwrap());
    }
    r.script(script).unwrap();
    r
}

const TUNE: &str = "garage part buy turbo 3\ngarage part buy weight_reduction 1\ngarage part buy weight_reduction 2
garage part buy weight_reduction 3\ngarage part buy racing_modification 1\ngarage part buy suspension 3
garage part buy transmission 3 only\ngarage part fit transmission 3\ngarage part buy muffler 1 only\nwait 0.2\n";
const DRIVE: &str = "drive - current\nwait 5\ndrive-key throttle down\nwait 12\n";

/// The bits of [`TUNE`]'s parts.
fn tuned_bits() -> u64 {
    [("turbo", 3), ("racing_modification", 1), ("suspension", 3), ("transmission", 3), ("muffler", 1)]
        .iter()
        .chain(&[("weight_reduction", 1), ("weight_reduction", 2), ("weight_reduction", 3)])
        .fold(0, |m, (k, s)| m | Item::of(k, *s).unwrap().bit())
}

#[test]
#[ignore = "needs the installed GT2 OVol"]
fn bought_parts_change_the_drive_and_replay_exact() {
    let Some(root) = gt2() else { return };
    let mut g = Garage::test(&["gt2-nr33n"]);
    g.progress.earn(1_000_000).unwrap();
    g.cars[0].value = Some(0);
    for modern in [false, true] {
        let top = |r: &Run| r.game.race.as_ref().expect("a race").top_speed;
        let stock = run(root.clone(), g.clone(), modern, None, DRIVE);
        let dir = std::env::temp_dir().join(format!("gtl-p0a-{}-{modern}", std::process::id()));
        let mut r = run(root.clone(), g.clone(), modern, Some(&dir), &format!("{TUNE}{DRIVE}"));
        let c = r.game.garage.cars[0].clone();
        assert_eq!(c.owned_bits(), tuned_bits(), "{:#x}", c.owned_bits());
        assert_eq!(c.body.as_deref().map(|b| b.len()), Some("gt2-nr33n".len()));
        assert_eq!(c.value, Some(1_010_000 - r.game.garage.progress.credits));
        let (a, b) = (top(&stock), top(&r));
        assert!(b > a + 3.0, "modern {modern}: top speed stock {a} m/s, tuned {b} m/s");
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let rec = game::record::Recording::read(&path).unwrap();
        let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        let rep = game::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
        assert!(rep.exact(), "{:?}", rep.diverged);
        assert!(r.dump().starts_with(&rep.dump()), "the replay's dump differs");
        println!(
            "{} free drive, 12 s of throttle: top speed stock {a:.2} m/s, tuned {b:.2} m/s; {} ticks, {} hashes, EXACT",
            if modern { "modern" } else { "classic" },
            rec.ticks(),
            rep.checked
        );
        let _ = std::fs::remove_dir_all(&dir);
        // saved and loaded: an equal career
        let b = file::encode(&r.game.garage);
        assert_eq!(file::decode(&b).unwrap(), r.game.garage);
    }
}

/// GT2's checks in GT2's order, a refusal changing nothing, buy only, stock back, and the parts that stay on.
#[test]
#[ignore = "needs the installed GT2 OVol"]
fn the_buy_rules() {
    let Some(root) = gt2() else { return };
    let shop = Shop::open(&[root]).unwrap();
    let item = |k, s| Item::of(k, s).unwrap();
    let mut g = Garage::test(&["gt2-nr33n", "gt4-x1"]);
    let refused = |g: &Garage, car: usize, i: Item, want: fn(&Refusal) -> bool| {
        let mut h = g.clone();
        for how in [Buy::Fit, Buy::Only] {
            let e = h.buy_part(&shop, car, i, how, 1).unwrap_err();
            assert!(want(&e), "{e}");
            assert_eq!(h, *g, "a refusal changes nothing");
        }
    };
    // not offered comes before the credits; the credits before owned and before the order of stages
    g.progress.credits = 0;
    let none = Item::all()
        .find(|i| shop.offers("gt2-nr33n").unwrap().iter().all(|o| o.item != *i))
        .expect("an item this car is not offered");
    refused(&g, 0, none, |e| matches!(e, Refusal::NotOffered(_)));
    refused(&g, 0, item("weight_reduction", 2), |e| matches!(e, Refusal::Credits { held: 0, .. }));
    g.progress.credits = 1_000_000;
    refused(&g, 0, item("weight_reduction", 2), |e| matches!(e, Refusal::Needs(_)));
    refused(&g, 0, item("weight_reduction", 3), |e| matches!(e, Refusal::Needs(_)));
    refused(&g, 0, Item::RACING_MODIFICATION, |e| matches!(e, Refusal::Needs(_)));
    refused(&g, 1, item("muffler", 1), |e| matches!(e, Refusal::Data(_)));
    refused(&g, 2, item("muffler", 1), |e| matches!(e, Refusal::NoCar));
    // bought only: owned, not fitted, the set-up untouched
    let price = g.buy_part(&shop, 0, item("muffler", 2), Buy::Only, 1).unwrap();
    assert_eq!((g.progress.credits, g.cars[0].setup), (1_000_000 - price, None));
    assert_eq!(g.cars[0].parts[0].paid, Some(price));
    refused(&g, 0, item("muffler", 2), |e| matches!(e, Refusal::Owned(_)));
    let muffler = item("muffler", 2).kind();
    assert_eq!(shop.fitted(&g.cars[0], muffler), Ok(Some(0)));
    g.fit_part(&shop, 0, item("muffler", 2)).unwrap();
    assert_eq!(shop.fitted(&g.cars[0], muffler), Ok(Some(2)));
    assert!(matches!(g.fit_part(&shop, 0, item("muffler", 1)), Err(Refusal::NotOwned(_))));
    g.fit_stock(&shop, 0, muffler).unwrap();
    assert_eq!(shop.fitted(&g.cars[0], muffler), Ok(Some(0)));
    assert!(matches!(g.fit_stock(&shop, 0, muffler), Err(Refusal::Stock(_))));
    assert!(g.cars[0].owns(item("muffler", 2)), "taken off, still owned");
    // a permanent part is fitted even when bought only, and stays
    let w = item("weight_reduction", 1);
    g.buy_part(&shop, 0, w, Buy::Only, 1).unwrap();
    assert_eq!(shop.fitted(&g.cars[0], w.kind()), Ok(Some(1)));
    assert!(matches!(g.fit_stock(&shop, 0, w.kind()), Err(Refusal::ForGood(_))));
    assert!(matches!(g.fit_part(&shop, 0, w), Err(Refusal::ForGood(_))));
    // an NA tune takes the turbo kit off; both stay owned
    g.buy_part(&shop, 0, item("turbo", 1), Buy::Fit, 1).unwrap();
    // a body the car does not have: refused, nothing paid
    g.buy_part(&shop, 0, item("weight_reduction", 2), Buy::Fit, 1).unwrap();
    g.buy_part(&shop, 0, item("weight_reduction", 3), Buy::Fit, 1).unwrap();
    let before = g.clone();
    let e = g.buy_part(&shop, 0, Item::RACING_MODIFICATION, Buy::Fit, 5);
    assert_eq!((e, &g), (Err(Refusal::NoBody(5)), &before));
    // the steps' words
    let (said, changed) = g.part_step(&shop, "list").unwrap();
    assert!(!changed && said.contains("weight_reduction 3"), "{said}");
    for bad in ["", "buy", "buy turbo x", "buy turbo 9", "buy asc 1 body 2", "fit turbo", "stock wings", "sell asc 1"] {
        assert!(g.part_step(&shop, bad).is_err(), "{bad}");
    }
    assert_eq!(g, before);
}

/// The recording of a session that starts with money and no cars: the replay starts with that money too.
#[test]
fn money_with_no_cars_is_recorded() {
    let mut g = Garage::default();
    g.progress.earn(5).unwrap();
    let dir = std::env::temp_dir().join(format!("gtl-p0a-money-{}", std::process::id()));
    let mut r = run(dir.join("no-install"), g.clone(), false, Some(&dir), "wait 2\n");
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = game::record::Recording::read(&path).unwrap();
    assert_eq!(rec.garage, g);
    let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let rep = game::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every body a racing modification can give has a model box, so it can race.
#[test]
#[ignore = "needs the installed GT2 OVol"]
fn every_racing_body_can_race() {
    let Some(root) = gt2() else { return };
    let o = ovol::io::Ovol::shared(&root).unwrap();
    let data = profile_classic::load::ClassicData::read(&o).unwrap();
    let (mut n, mut no_box, mut no_record) = (0, Vec::new(), 0);
    for r in data.cars.racing_modify.iter().filter(|r| r.stage > 0) {
        let body = u32::from_ne_bytes(r.body_id.to_ne_bytes());
        n += 1;
        if data.model(body).is_none() {
            no_box.push(id_of(body));
        }
        let key = ovol::models::container::key::Key {
            id: id_of(body),
            kind: ovol::models::container::kind::Kind::Car.tag(),
            sub: 0,
        };
        no_record += usize::from(o.which(&key).is_none());
    }
    println!("racing bodies: {n}, {} with no model box, {no_record} with no car record", no_box.len());
    assert!(n > 100 && no_box.is_empty(), "{no_box:?}");
}
