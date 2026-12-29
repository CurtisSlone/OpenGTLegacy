//! The one-off parts on the installed content: GT Auto's stock, page and save with them, and what
//! their bonuses do in both physics models.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use career::parts::stock::{DAYS, Stocked, period};
use career::parts::{Effect, Grade, Totals, oneoff, serial, table};
use game::garage::gtauto::{Desk, model};
use game::garage::parts::{At, Origin, Part, cap, fit};
use game::garage::shop::{Buy, Refusal, Shop, graded_price};
use game::garage::{Garage, OwnedCar, careers, file};
use menu::garage::{Row, Units};
use menu::gtauto::{Model, State, Which};
use cardb::RaceSpec;
use cardb::ids::CarId;
use cardb::part_scales::peak_power;
use cardb::settings::Setting;
use cardb::shop::{Item, kind_of};
use profile_classic::load::{ClassicData, race_init_spec};
use profile_classic::physics::spec_expand::{RollingResistance, SpecContext, SpecDriver, expand};
use modern_core::params::ModernParams;

fn roots() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    ["gt2", "gt1", "gt3", "gt4"]
        .map(|t| PathBuf::from(&home).join(".cache/gt-legacy/ovol").join(t))
        .into_iter()
        .filter(|p| p.is_dir())
        .collect()
}

fn shop(on: bool) -> Shop {
    Shop::open(&roots()).unwrap().maker_stages(true).engine_vendors(true).one_offs(on)
}

fn garage(cars: &[&str], seed: u64) -> Garage {
    let mut g = Garage::test(cars);
    g.progress.credits = 1_000_000_000_000;
    g.events.seed = seed;
    g
}

fn page(shop: &Shop, g: &Garage) -> Model {
    let d = Desk::open(shop, g).unwrap();
    let rows: Vec<Row> = Vec::new();
    let m = model(shop, g, &d, &rows, Some(&str::to_string), Units::Us);
    assert_eq!(m.refused, None);
    m
}

/// The careers' one-offs: seed, period, part.
fn many(seeds: u64, periods: u32) -> Vec<(u64, u32, Stocked)> {
    let mut v = Vec::new();
    for seed in 0..seeds {
        let g = garage(&[], seed);
        let draw = |w: &str| g.events.draw64(w);
        v.extend((0..periods).filter_map(|p| Some((seed, p, oneoff::of_period(p, &draw)?))));
    }
    v
}

fn part(s: &Stocked) -> Part {
    Part { id: 0, kind: s.kind.into(), stage: s.stage, make: Some(s.make.clone()), origin: Origin::Shop, paid: None }
}

/// Gives car 0 everything the one-off `s` needs to go on, and fits the Standard part it replaces where there is one.
fn ready(g: &mut Garage, shop: &Shop, s: &Stocked) {
    let car = g.cars[0].id.clone();
    let Some(item) = Item::of(s.kind, s.stage) else { return };
    let offers = shop.offers(&car).unwrap();
    let mut need = item.needs();
    let mut all = vec![item];
    while let Some(n) = need {
        all.push(n);
        need = n.needs();
    }
    for i in all.into_iter().rev().filter(|i| offers.iter().any(|o| o.item == *i)) {
        if !g.cars[0].owns_standard(i) {
            g.give_standard(shop, 0, i, true).unwrap();
        }
    }
    for stage in g.stages_missing(shop, 0, &part(s)).unwrap() {
        let b = table::brand(&s.make.brand).unwrap();
        let m = career::parts::vendor::roll(b, s.kind, stage, &|_| 5).unwrap();
        g.give_graded(shop, 0, &serial(s.kind, stage, &m).unwrap(), (Origin::Prize, None), false).unwrap();
    }
}

/// The content IDs of an install's cars.
fn cars_of(o: &ovol::io::Ovol) -> Vec<String> {
    let car = ovol::models::container::kind::Kind::Car.tag();
    let rows = o.volumes.iter().flat_map(|(_, v)| (0..v.index.len()).map(move |i| (v, v.index.row(i))));
    let all: BTreeSet<String> = rows.filter(|(_, r)| r.kind == car).map(|(v, r)| v.index.id(r.id).to_string()).collect();
    all.into_iter().collect()
}

/// Two cars, then every third GT2 car, then some of the other titles'.
fn cars(shop: &Shop) -> Vec<String> {
    let all = shop.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id)).step_by(3);
    let others = ["gt1", "gt3"].into_iter().flat_map(|t| {
        let at = roots().into_iter().find(|r| r.ends_with(t)).map(|r| ovol::io::Ovol::shared(&r).unwrap());
        at.into_iter().flat_map(|o| cars_of(&o)).step_by(25)
    });
    let v = ["gt2-nr33n", "gt4-cizt0001"].into_iter().map(String::from).chain(all).chain(others);
    v.filter(|c| shop.offers(c).is_ok_and(|o| o.len() > 20)).collect()
}

/// A car that is sold NA tunes and no turbo.
fn na_car(shop: &Shop) -> String {
    let sold = |c: &String, kind: &str| shop.offers(c).unwrap().iter().any(|o| o.item.kind().id == kind);
    cars(shop).into_iter().find(|c| sold(c, "na_tune") && !sold(c, "turbo")).unwrap()
}

/// The rest of the stock is the same part for part with the one-offs and without, and there is one at most.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn nothing_else_in_the_stock_changes() {
    let (with, without) = (shop(true), shop(false));
    let mut seen = 0;
    for seed in 1..4 {
        let mut g = garage(&["gt2-nr33n"], seed);
        for p in 0..40 {
            g.progress.day = p * DAYS + 3;
            let (mut a, b) = (g.stock_for(&with, 0).unwrap(), g.stock_for(&without, 0).unwrap());
            let once = a.last().is_some_and(|s| s.make.one_off.is_some()).then(|| a.pop()).flatten();
            assert_eq!(a, b);
            assert!(a.iter().all(|s| s.make.grade() != Grade::OneOff));
            assert_eq!(once, g.one_off());
            assert_eq!(g.stock_for(&with, 0).unwrap().last().filter(|s| s.make.one_off.is_some()), once.as_ref());
            seen += u32::from(once.is_some());
        }
    }
    assert!((65..95).contains(&seen), "{seen} of 120");
}

/// Every bonus and drawback a one-off can have changes what each physics model drives with, on every kind of car it goes on.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn both_models_feel_every_bonus() {
    let shop = shop(true);
    let o = ovol::io::Ovol::shared(&roots()[0]).unwrap();
    let data = ClassicData::read(&o).unwrap();
    let rolling = RollingResistance { tarmac: 50, speed_curve: vec![(0, 4096), (1 << 20, 4096)] };
    let cx = SpecContext {
        driver: SpecDriver::Other,
        event_ai_grip: [[0; 2]; 4],
        ai_grip_mix: [4096; 4],
        dirt_course: false,
        air_factor: 3276,
        rolling: &rolling,
        overlay: &data.tables.overlay,
        tables: &data.tables.classic,
    };
    let both = |s: &RaceSpec| {
        let c = expand(s, &cx);
        let m = ModernParams::from_classic(&c, &Default::default());
        (format!("{c:#?}"), format!("{m:#?}"))
    };
    let spec = |c: &OwnedCar| {
        let s = shop.work(c).unwrap().spec(&shop, c).unwrap();
        match c.id.strip_prefix("gt2-").and_then(CarId::from_code) {
            Some(code) => race_init_spec(s, &data.gear_fill, data.model(code.0).unwrap()),
            None => s,
        }
    };
    let cars = cars(&shop);
    let top = |g: &Garage, set: Setting| {
        let (w, c) = (shop.work(&g.cars[0]).unwrap(), &g.cars[0]);
        w.rows(&shop, c).unwrap().read(&w.tune, set).unwrap().last().unwrap_or_else(|| panic!("{}: no {set:?}", c.id)).max
    };
    // one of each: the kind, the bonus and how it is (its effects), at its weakest
    type Sort = (&'static str, u8, char, Vec<u8>);
    let mut some: BTreeMap<Sort, (u8, Stocked)> = BTreeMap::new();
    for (.., s) in many(60, 300) {
        for m in &s.make.mods {
            let key = (s.kind, s.stage, m.key, m.effects.iter().map(|e| e.0.code()).collect());
            let x = some.entry(key).or_insert_with(|| (m.step, s.clone()));
            if m.step < x.0 {
                *x = (m.step, s.clone());
            }
        }
    }
    let (mut tried, mut feel, mut effects) = (0, BTreeMap::<String, [u32; 3]>::new(), BTreeSet::new());
    for ((kind, stage, key, _), (_, s)) in &some {
        let on: Vec<&String> = cars.iter().filter(|c| {
            let g = Garage::test(&[c]);
            shop.offer_for(&g.cars[0], &part(s)).is_ok_and(|o| o.is_some())
        }).take(8).collect();
        assert!(on.len() > 2, "{kind} {stage}: cars {on:?}");
        for id in on {
            let mut g = garage(&[id], 0);
            ready(&mut g, &shop, s);
            let was = g.clone();
            let ser = serial(s.kind, s.stage, &s.make).unwrap();
            g.give_graded(&shop, 0, &ser, (Origin::Prize, None), true).unwrap_or_else(|e| panic!("{id} {ser}: {e}"));
            let a = spec(&was.cars[0]);
            let std = both(&a);
            let m = s.make.mods.iter().find(|m| m.key == *key).unwrap();
            for (e, v) in &m.effects {
                tried += 1;
                effects.insert(*e);
                let set = match (e, *kind) {
                    (Effect::SettingRange, "suspension") => Some(Setting::Camber),
                    (Effect::SettingRange, "transmission") => Some(Setting::Gears),
                    (Effect::SettingRange, _) => Some(Setting::LsdAccel),
                    (Effect::BrakeBalanceRange, _) => Some(Setting::BrakeBalance),
                    _ => None,
                };
                let row = feel.entry(format!("{:?} {e:?}", table::family(kind).unwrap())).or_default();
                row[0] += 1;
                if let Some(set) = set {
                    if set == Setting::BrakeBalance {
                        let c = Item::of("brake_controller", 1).unwrap();
                        let (mut a, mut b) = (was.clone(), g.clone());
                        if a.give_standard(&shop, 0, c, true).is_err() {
                            row[0] -= 1;
                            continue;
                        }
                        b.give_standard(&shop, 0, c, true).unwrap();
                        assert!(top(&b, set) > top(&a, set), "{id} {ser} {e:?}");
                    } else {
                        assert!(top(&g, set) > top(&was, set), "{id} {ser} {e:?}");
                    }
                    (row[1], row[2]) = (row[1] + 1, row[2] + 1);
                    continue;
                }
                let mut x = a.clone();
                fit(&mut x, &format!("{}:{v}", e.code()).parse().unwrap());
                let now = both(&x);
                if *e == Effect::Weight && a.body.weight.0 < 900 {
                    // GT2's race start counts 3 kg of 5 below 900 kg and none below 750 (`mass_floor`)
                    row[0] -= 1;
                    continue;
                }
                row[1] += u32::from(now.0 != std.0);
                row[2] += u32::from(now.1 != std.1);
                if now.0 == std.0 || now.1 == std.1 {
                    println!("quiet: {id} {ser} {e:?} {v} classic {} modern {}", now.0 != std.0, now.1 != std.1);
                }
            }
        }
    }
    println!("{} parts' bonuses, {tried} on cars; line: tried, felt in classic, felt in modern", some.len());
    for (k, v) in &feel {
        println!("{k}: {v:?}");
        assert!(v[0] > 0 && v[1] == v[0] && v[2] == v[0], "{k}: {v:?}");
    }
    assert!(effects.len() >= 18, "{effects:?}");
}

/// The best one-off of every kind at once keeps the caps.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_caps_hold_with_one_offs() {
    let shop = shop(true);
    let all = many(40, 300);
    let (mut n, mut reached) = (0, [0; 3]);
    for id in cars(&shop).iter().take(40) {
        let c = Garage::test(&[id]).cars.remove(0);
        let s = shop.work(&c).unwrap().spec(&shop, &c).unwrap();
        for from in 0..12 {
            let mut on: BTreeMap<&str, &Stocked> = BTreeMap::new();
            for (.., s) in all.iter().skip(from * 700) {
                on.entry(s.kind).or_insert(s);
            }
            let t = Totals::of(on.iter().map(|(k, s)| (*k, &s.make)));
            let mut x = s.clone();
            fit(&mut x, &t);
            let power = peak_power(&x).unwrap() / peak_power(&s).unwrap() - 1.0;
            let kg = 1.0 - f64::from(x.body.weight.0) / f64::from(s.body.weight.0);
            let grip = f64::from(x.tire_scales.grip) / 4096.0 - 1.0;
            // (the torque is in whole steps, coarse on a 46 hp car)
            let one = 0.003;
            assert!(power <= cap::POWER + one && kg <= cap::WEIGHT && grip <= cap::GRIP + 0.0005, "{id}: {power} {kg} {grip}");
            reached[0] += u32::from(power > cap::POWER - 0.01);
            reached[1] += u32::from(kg > cap::WEIGHT - 0.005);
            reached[2] += u32::from(grip > 0.02);
            n += 1;
        }
    }
    println!("{n} cars with a one-off of every kind: at the power cap {}, at the weight cap {}, grip over 2% {}", reached[0], reached[1], reached[2]);
    assert!(reached[0] > 0 && reached[1] > 0);
}

/// A career with an engine one-off in some period that waits for lower stages, on a car that takes it.
fn waiting(shop: &Shop) -> (Garage, Stocked) {
    for seed in 1..200 {
        let mut g = garage(&["gt2-nr33n", "gt4-cizt0001"], seed);
        for p in 0..10 {
            g.progress.day = p * DAYS + 4;
            let Some(s) = g.one_off().filter(|s| s.kind == "turbo" && s.stage == 3) else { continue };
            if shop.offer_for(&g.cars[0], &part(&s)).unwrap().is_some() {
                return (g, s);
            }
        }
    }
    panic!("none")
}

/// Waits for the maker's lower stages, is bought and fitted, is gone with that, also after it was sold and the save loaded,
/// and the period after.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn one_copy_bought_sold_and_gone() {
    let shop = shop(true);
    let (mut g, s) = waiting(&shop);
    let ser = serial(s.kind, s.stage, &s.make).unwrap();
    let brand = table::brand(&s.make.brand).unwrap();
    let name = format!("{} {}", brand.name, s.make.one_off.as_ref().unwrap().name);
    let find = |m: &Model| m.fresh().next().filter(|r| r.grade == menu::gtauto::Grade::OneOff).cloned();
    let row = find(&page(&shop, &g)).unwrap();
    assert_eq!((&row.maker, &row.serial, &row.key.which), (&name, &ser, &Which::Stock(ser.clone())));
    assert_eq!(row.needs, [1, 2]);
    let says = format!("Needs {} stage 1 and 2 first. Gone in 6 days.", brand.name);
    assert_eq!(row.state, State::Blocked(says));
    assert!(matches!(g.buy_graded(&shop, 0, &ser, Buy::Fit), Err(Refusal::Stages { .. })));
    assert!(matches!(g.buy_graded(&shop, 0, &ser, Buy::Only), Err(Refusal::Stages { .. })));
    // its maker sells the lower stages now
    for stage in 1..3 {
        let low = g.stock_for(&shop, 0).unwrap();
        let low = low.iter().find(|x| x.kind == s.kind && x.stage == stage && x.make.brand == s.make.brand).unwrap();
        g.buy_graded(&shop, 0, &serial(low.kind, low.stage, &low.make).unwrap(), Buy::Fit).unwrap();
    }
    let row = find(&page(&shop, &g)).unwrap();
    assert_eq!((&row.state, row.note.as_str()), (&State::ForSale, "6 days left, then gone for good."));
    let offer = shop.offer_for(&g.cars[0], &part(&s)).unwrap().unwrap();
    assert_eq!(row.price, graded_price(offer.price, &s.make));
    assert!((2.0..=3.0).contains(&(row.price as f64 / f64::from(offer.price))));
    let was = file::encode(&g)[4];
    assert_eq!(was, 12, "no one-off yet: the version there was");
    let held = g.progress.credits;
    let paid = g.buy_graded(&shop, 0, &ser, Buy::Fit).unwrap();
    assert_eq!((paid, g.progress.credits), (row.price, held - row.price));
    let gone = |g: &Garage| {
        assert!(g.one_off().is_none() && find(&page(&shop, g)).is_none());
        assert!(g.clone().buy_graded(&shop, 0, &ser, Buy::Only).is_err());
    };
    gone(&g);
    let id = g.parts_made;
    assert!(g.cars[0].graded_on.contains(&id));
    // three of the maker's: it counts as any other
    let m = page(&shop, &g);
    let on = m.kind("turbo").unwrap().1.on().unwrap().clone();
    assert_eq!((&on.maker, on.state, on.kit.unwrap().title), (&name, State::Fitted, format!("{} on the car: 1", brand.name)));
    // the save holds it, with its name
    let b = file::encode(&g);
    assert_eq!((b[4], file::decode(&b).as_ref()), (14, Ok(&g)));
    // it moves to another car and back, and sells for a quarter of what it costs
    g.fit_stock(&shop, 0, kind_of("turbo").unwrap()).unwrap();
    assert_eq!(g.part(id).unwrap().0, At::Car(0));
    let got = g.sell_part(&shop, 0, id).unwrap();
    assert!(got > 0 && got <= paid / 4 && got >= paid / 4 - 1, "{got} of {paid}");
    gone(&g);
    let g = file::decode(&file::encode(&g)).unwrap();
    gone(&g);
    // a copied career has it sold out too, and a renamed one
    let d = std::env::temp_dir().join(format!("gtl-oneoffs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("career.gtls"), file::encode(&g)).unwrap();
    careers::Op::Copy(1).run(&d).unwrap();
    careers::Op::Rename(2, "Second".into()).run(&d).unwrap();
    let copy = file::decode(&std::fs::read(d.join(careers::file_name(2))).unwrap()).unwrap();
    assert_eq!(copy, Garage { name: Some("Second".into()), ..g.clone() });
    gone(&copy);
    std::fs::remove_dir_all(&d).unwrap();
    // later periods have others, never this one
    let mut later = g.clone();
    let mut seen = BTreeSet::new();
    for p in period(g.progress.day) + 1..400 {
        later.progress.day = p * DAYS;
        if let Some(x) = later.one_off() {
            let t = serial(x.kind, x.stage, &x.make).unwrap();
            assert!(t != ser && seen.insert(t));
        }
    }
    assert!(seen.len() > 200);
}

/// One that was not bought is gone with its period; a save on the next day still has it.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn missed_is_gone() {
    let shop = shop(true);
    let (mut g, s) = waiting(&shop);
    g = file::decode(&file::encode(&g)).unwrap();
    assert_eq!(g.one_off().as_ref(), Some(&s));
    g.progress.day += 5;
    assert_eq!(g.one_off().as_ref(), Some(&s), "its last day");
    let ser = serial(s.kind, s.stage, &s.make).unwrap();
    assert!(page(&shop, &g).fresh().next().is_some_and(|r| r.state == State::Blocked(format!("Needs {} stage 1 and 2 first. Gone in 1 day.", table::brand(&s.make.brand).unwrap().name))));
    g.progress.day += 1;
    assert_ne!(g.one_off().as_ref(), Some(&s));
    assert!(g.buy_graded(&shop, 0, &ser, Buy::Only).is_err());
}

/// One that this car cannot have is shown all the same, with what it fits.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_part_for_another_car_says_so() {
    let shop = shop(true);
    let (na, mut said) = (na_car(&shop), BTreeSet::new());
    'seeds: for seed in 1..60 {
        let mut g = garage(&["gt2-nr33n", &na, "gt4-cizt0001"], seed);
        for p in 0..20 {
            g.progress.day = p * DAYS;
            let Some(s) = g.one_off() else { continue };
            for car in 0..g.cars.len() {
                g.current = Some(car);
                let fits = |c: &OwnedCar| shop.offer_for(c, &part(&s)).unwrap().is_some();
                let m = page(&shop, &g);
                assert_eq!(m.one_off.is_none(), fits(&g.cars[car]));
                let first = m.fresh().next().unwrap();
                assert_eq!(first.serial, serial(s.kind, s.stage, &s.make).unwrap());
                let Some(r) = m.one_off else { continue };
                let n = g.cars.iter().filter(|c| fits(c)).count();
                let State::Blocked(why) = &r.state else { panic!("{r:?}") };
                assert!(why.ends_with("10 days left, then gone for good."), "{why}");
                let start = if n == 0 { "It fits none of your cars." } else { "It fits your " };
                assert!(why.starts_with(start) && (n == 2) == why.contains("1 more of your cars"), "{n} {why}");
                assert_eq!(r.price > 0, n > 0);
                assert!(g.clone().buy_graded(&shop, car, &r.serial, Buy::Only).is_err());
                said.insert(n);
                if said.len() == 3 {
                    break 'seeds;
                }
            }
        }
    }
    assert_eq!(said.len(), 3, "{said:?}");
}

/// A list to look at: one career's first one-offs on a car that takes each.
#[test]
#[ignore = "prints a list; needs the installed OVol of the titles"]
fn samples() {
    let shop = shop(true);
    let cars = cars(&shop);
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let g = garage(&[], seed);
    let mut n = 0;
    for p in 0..60 {
        let Some(s) = oneoff::of_period(p, &|w| g.events.draw64(w)) else { continue };
        let found = cars.iter().find_map(|c| Some((c, shop.offer_for(&Garage::test(&[c]).cars[0], &part(&s)).ok()??)));
        let Some((car, o)) = found else { continue };
        let mut g = garage(&[car], seed);
        g.progress.day = p * DAYS;
        let m = page(&shop, &g);
        let r = m.fresh().next().unwrap();
        let mods: Vec<String> = r.mods.iter().map(|m| m.text()).collect();
        println!("{} | {} ({}) | {} | {} | {} on {car}, GT2 {}", r.maker, r.name, s.kind, mods.join(", "), r.serial, r.price, o.price);
        n += 1;
        if n == 15 {
            break;
        }
    }
    assert!(n == 15);
}
