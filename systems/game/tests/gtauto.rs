//! GT Auto on the installed content: GT2's settings rules against the legacy model's numbers, and every page
//! of the Shop, the Installed page and the Settings on cars of every title.
//!
//! ```text
//! GTAUTO_LEGACY   lines of `CODE SETUP op MODE values RESULT` (tab separated) from legacy's settings.py
//! ```

use std::path::PathBuf;

use game::garage::gtauto::{Desk, model, settings_changed};
use game::garage::shop::Shop;
use game::garage::{Garage, file};
use menu::garage::Units;
use menu::gtauto::{Model, Outcome, State};
use cardb::fit::Fitter;
use cardb::ids::CarId;
use cardb::settings::{Rows, Setting};
use cardb::setup;

fn roots() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    ["gt2", "gt1", "gt3", "gt4"]
        .map(|t| PathBuf::from(&home).join(".cache/gt-legacy/ovol").join(t))
        .into_iter()
        .filter(|p| p.is_dir())
        .collect()
}

/// The content IDs of an install's cars.
fn cars_of(o: &ovol::io::Ovol) -> Vec<String> {
    let car = ovol::models::container::kind::Kind::Car.tag();
    let mut v: Vec<String> = Vec::new();
    for (_, vol) in &o.volumes {
        for i in 0..vol.index.len() {
            let r = vol.index.row(i);
            if r.kind == car {
                v.push(vol.index.id(r.id).to_string());
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

#[test]
#[ignore = "needs the installed GT2 OVol and GTAUTO_LEGACY"]
fn settings_as_legacy() {
    let Ok(path) = std::env::var("GTAUTO_LEGACY") else { return };
    let o = ovol::io::Ovol::shared(&roots()[0]).unwrap();
    let data = profile_classic::load::ClassicData::read(&o).map_err(|e| e.0).unwrap();
    let mut n = [0usize; 3];
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let w: Vec<&str> = line.split('\t').collect();
        let [code, set, op, mode, arg, want] = w.as_slice() else { panic!("{line}") };
        let f = Fitter::new(&data.cars, &data.gear_fill, CarId::from_code(code).unwrap().0).unwrap();
        let on = Rows::gt2(f);
        let stored: [u8; setup::SETUP_SIZE] = file::unhex(set).unwrap().try_into().unwrap();
        let mut t = setup::decode(&stored);
        let s = Setting::ALL[mode.parse::<usize>().unwrap()];
        let rows = on.read(&t, s).unwrap();
        let what = format!("{code} {s:?} {op} {arg}");
        match *op {
            "R" => {
                n[0] += 1;
                let got: Vec<String> = rows.iter().map(|r| format!("{},{},{}", r.value, r.min, r.max)).collect();
                let got = if got.is_empty() { "-".into() } else { got.join(";") };
                // the game's one change: the lowest ASC and TCS value is 1
                let want = match s {
                    Setting::Asc | Setting::Tcs => want.replace(",0,", ",1,"),
                    _ => want.to_string(),
                };
                assert_eq!(got, want, "{what}");
            }
            "D" => {
                n[1] += 1;
                on.reset(&mut t, s).unwrap();
                assert_eq!(file::hex(&setup::encode(&t)), *want, "{what}");
            }
            _ => {
                n[2] += 1;
                for (r, v) in rows.iter().zip(arg.split(',')) {
                    let v: i32 = v.parse().unwrap();
                    if v == 0 && matches!(s, Setting::Asc | Setting::Tcs) {
                        break;
                    }
                    on.write(&mut t, s, r.at, v).unwrap();
                }
                if arg != &"0" {
                    assert_eq!(file::hex(&setup::encode(&t)), *want, "{what}");
                }
            }
        }
    }
    println!("read {} reset {} written {}", n[0], n[1], n[2]);
    assert!(n.iter().all(|x| *x > 1000));
}

/// The pages of every `GTAUTO_EVERY`th car (default 12) of each title: worked out stock, then every part bought and
/// fitted, every setting moved, a preset saved and loaded back.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_titles_cars() {
    let every: usize = std::env::var("GTAUTO_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let shop = Shop::open(&roots()).unwrap().maker_stages(true).engine_vendors(true);
    let mut slowest = (0.0f64, String::new());
    for root in roots() {
        let o = ovol::io::Ovol::shared(&root).unwrap();
        let ids = cars_of(&o);
        let (mut cars, mut none, mut bought, mut moved) = (0, 0, 0, 0);
        for id in ids.iter().step_by(every) {
            let mut g = Garage::test(&[id]);
            g.progress.credits = 100_000_000;
            let d = match Desk::open(&shop, &g) {
                Ok(d) => d,
                Err(e) => {
                    println!("  no parts: {id}: {e}");
                    none += 1;
                    continue;
                }
            };
            let at = std::time::Instant::now();
            let mut m = model(&shop, &g, &d, &[], Some(&str::to_string), Units::Us);
            let t = at.elapsed().as_secs_f64();
            if t > slowest.0 {
                slowest = (t, id.clone());
            }
            if let Some(e) = &m.refused {
                println!("  no parts: {id}: {e}");
                none += 1;
                continue;
            }
            cars += 1;
            shows_what_is_on(&shop, &g, &m, id);
            // buy whatever can be bought until nothing can
            let sold = |m: &Model| m.rows().find(|r| r.state == State::ForSale).map(|r| r.key.clone());
            while let Some(key) = sold(&m) {
                let buy = Outcome::Buy {
                    key,
                    fit: true,
                    body: 1,
                };
                g.gtauto(&shop, &d, &buy).unwrap_or_else(|e| panic!("{id}: {buy:?}: {e}"));
                bought += 1;
                m = model(&shop, &g, &d, &[], Some(&str::to_string), Units::Us);
                assert_eq!(m.refused, None, "{id}: after {buy:?}");
                shows_what_is_on(&shop, &g, &m, id);
            }
            let before = g.cars[0].setup;
            g.gtauto(&shop, &d, &Outcome::Save(1)).unwrap();
            settings_changed(&mut m, &shop, &g, &d, Units::Metric).unwrap();
            for r in m.sets.iter().flat_map(|t| &t.rows) {
                for c in &r.cells {
                    assert!((c.min..=c.max).contains(&c.came) && c.min <= c.max, "{id}: {} {c:?}", r.name);
                    assert!((0.0..=1.0).contains(&c.place(c.value)), "{id}: {} {c:?}", r.name);
                    let by = if c.value < c.max { 1 } else { -1 };
                    let step = Outcome::Step {
                        setting: r.setting,
                        at: c.at,
                        by,
                    };
                    if c.least != c.most {
                        let was = shop.work(&g.cars[0]).unwrap().tune;
                        assert!(g.gtauto(&shop, &d, &step).unwrap().is_some(), "{id}: {} did not move", r.name);
                        // and it is there when the garage's set-up is read again
                        assert_ne!(shop.work(&g.cars[0]).unwrap().tune, was, "{id}: {} was lost", r.name);
                        moved += 1;
                    }
                }
            }
            g.gtauto(&shop, &d, &Outcome::Load(1)).unwrap();
            if let (Some(a), Some(b)) = (before, g.cars[0].setup) {
                let (mut a, b) = (setup::decode(&a), setup::decode(&b));
                // (the reverse gear is no setting: the auto setting fills it for the tires on now)
                a.settings.gear_ratios[0] = b.settings.gear_ratios[0];
                assert_eq!(a.settings, b.settings, "{id}: the preset's settings back");
            }
            let bytes = file::encode(&g);
            assert_eq!(file::decode(&bytes).unwrap(), g, "{id}: the save");
            let made = g.cars[0].parts.iter().filter_map(|p| Some(p.make.as_ref()?.generation)).max();
            assert_eq!(bytes[4], [5, 8, 12][usize::from(made.unwrap_or(0))]);
        }
        println!(
            "{}: {cars} cars ({none} without parts), {bought} parts bought, {moved} settings moved",
            root.file_name().unwrap().to_string_lossy()
        );
        assert!(cars > 0 && bought > cars && moved > cars);
    }
    println!("the slowest page: {:.3} s ({})", slowest.0, slowest.1);
}

/// The page has every slot once, one part of each on the car, and it is the one that is: its stage, and which of them.
fn shows_what_is_on(shop: &Shop, g: &Garage, m: &Model, id: &str) {
    use menu::gtauto::Which;
    use cardb::shop::kind_of;
    let c = &g.cars[0];
    assert_eq!(m.kinds.len(), 22, "{id}");
    for k in &m.kinds {
        let Some(kind) = kind_of(&k.id) else {
            assert_eq!(k.id, "wheels");
            continue;
        };
        let on: Vec<_> = k.rows.iter().filter(|r| r.state == State::Fitted).collect();
        assert_eq!(on.len(), 1, "{id}: {}: {on:?}", k.id);
        let stage = shop.fitted(c, kind).unwrap().unwrap();
        // (a racing modification's stage is its body)
        let stage = if k.id == "racing_modification" { stage.min(1) } else { stage };
        assert_eq!(on[0].col, stage, "{id}: {}", k.id);
        match c.graded_of(&k.id) {
            Some(p) => assert_eq!(on[0].key.which, Which::Owned(p.id), "{id}: {}", k.id),
            None => assert_eq!(on[0].key.which, Which::Standard, "{id}: {}", k.id),
        }
        assert!(k.rows.iter().all(|r| k.stages.iter().any(|s| s.0 == r.col)), "{id}: {}: a part with no column", k.id);
    }
}

/// A rally goes on the car's own dirt tires, for that drive only, and no other race does.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_races_tires() {
    use cardb::shop::{Item, kind_of};
    let shop = Shop::open(&roots()).unwrap();
    for id in ["gt2-nr33n", "gt3-am0006", "gt4-cizt0001"] {
        let mut g = Garage::test(&[id]);
        g.progress.credits = 1_000_000;
        assert_eq!(shop.for_race(&g.cars[0], true).unwrap(), g.cars[0], "{id}: none owned: as it is");
        let dirt = Item::of("tires", game::garage::shop::DIRT).unwrap();
        g.buy_part(&shop, 0, dirt, game::garage::shop::Buy::Only, 1).unwrap();
        assert_eq!(on_of(&shop, &g, true), Some(7), "{id}");
        assert_eq!(on_of(&shop, &g, false), Some(0), "{id}");
        let own = shop.fitted(&g.cars[0], kind_of("tires").unwrap()).unwrap();
        assert_eq!(own, Some(0), "{id}: the car itself did not change");
        g.fit_part(&shop, 0, dirt).unwrap();
        assert_eq!(on_of(&shop, &g, false), Some(0), "{id}: dirt tires fitted do not go on a road race");
        assert_eq!(on_of(&shop, &g, true), Some(7), "{id}");
    }
}

fn on_of(shop: &Shop, g: &Garage, rally: bool) -> Option<u8> {
    let c = shop.for_race(&g.cars[0], rally).unwrap();
    shop.fitted(&c, cardb::shop::kind_of("tires").unwrap()).unwrap()
}

/// A graded part with a setting range opens its settings wider on a GT2 car and on another title's, a value past the
/// Standard range stays through the save's block and the race build, and the Standard part closes it again.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_graded_part_opens_its_settings_wider() {
    use career::parts::{brand, mods_of, part_key, roll, serial};
    use game::garage::parts::Origin;
    use game::garage::shop::Buy;
    use cardb::shop::{Item, kind_of};
    let shop = Shop::open(&roots()).unwrap();
    // the first rolled part of a kind with the modifier `key`
    let with = |b: &str, kind: &str, stage: u8, key: char| {
        let b = brand(b).unwrap();
        assert!(part_key(kind, stage).is_some() && mods_of(kind, stage, b.grade).iter().any(|d| d.key == key));
        (0u64..500)
            .find_map(|n| {
                let draw = |w: &str| w.bytes().fold(n.wrapping_mul(0x9E37_79B9), |a, c| {
                    (a ^ u64::from(c)).wrapping_mul(0x0100_0000_01B3) % 0xFFFF_FFFB
                });
                let m = roll(b, kind, stage, &draw)?;
                m.mods.iter().any(|m| m.key == key).then(|| serial(kind, stage, &m).unwrap())
            })
            .unwrap()
    };
    for id in ["gt2-nr33n", "gt4-cizt0001"] {
        let mut g = Garage::test(&[id]);
        g.progress.credits = 10_000_000;
        for (kind, stage) in [("suspension", 3), ("transmission", 3), ("lsd", 4), ("brakes", 1), ("brake_controller", 1)] {
            let it = Item::of(kind, stage).unwrap();
            g.buy_part(&shop, 0, it, Buy::Fit, 1).unwrap();
        }
        for (b, kind, stage, key, what) in [
            ("BD", "suspension", 3, 'V', Setting::Spring),
            ("BD", "suspension", 3, 'V', Setting::RideHeight),
            ("CD", "transmission", 3, 'V', Setting::Gears),
            ("CD", "lsd", 4, 'V', Setting::LsdAccel),
            ("BD", "brakes", 1, 'M', Setting::BrakeBalance),
        ] {
            let read = |g: &Garage| {
                let w = shop.work(&g.cars[0]).unwrap();
                w.rows(&shop, &g.cars[0]).unwrap().read(&w.tune, what).unwrap()
            };
            let was = *read(&g).last().unwrap();
            let s = with(b, kind, stage, key);
            g.give_graded(&shop, 0, &s, (Origin::Prize, None), true).unwrap();
            let now = *read(&g).last().unwrap();
            assert!(now.max > was.max, "{id} {what:?}: {now:?} was {was:?}");
            assert!(now.min < was.min || what != Setting::Spring, "{id} {what:?}: {now:?} was {was:?}");
            // set to its top, the value is there when the block is read again, and the range does not creep
            let w = shop.work(&g.cars[0]).unwrap();
            let mut t = w.tune;
            let on = w.rows(&shop, &g.cars[0]).unwrap();
            assert!(on.write(&mut t, what, now.at, i32::MAX).unwrap());
            g.cars[0].setup = Some(setup::encode(&t));
            let top = *read(&g).last().unwrap();
            assert_eq!((top.value, top.max), (now.max, now.max), "{id} {what:?}");
            // the race's car has it too (an imported car's settings are read again there)
            let q = g.drive_request("gt2-midfield").unwrap();
            assert_eq!(q.parts, g.cars[0].totals());
            g.fit_part(&shop, 0, Item::of(kind, stage).unwrap()).unwrap();
            assert_eq!(read(&g).last().unwrap().max, was.max, "{id} {what:?}: the Standard part's range");
            assert!(g.cars[0].graded_of(kind_of(kind).unwrap().id).is_none());
        }
    }
}

/// GT Auto's stock on two cars: bought from the page, gone from the stock, moved to a car that is offered the same part
/// and sold, with the credits right each time; an NA tune takes a graded turbo's modifiers off with it.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn graded_parts_bought_moved_and_sold() {
    use game::garage::parts::{At, Origin};
    use menu::gtauto::{Grade, Which};
    use cardb::shop::kind_of;
    let shop = Shop::open(&roots()).unwrap();
    let mut g = Garage::test(&["gt2-nr33n", "gt4-cizt0001", "gt2-nr33n"]);
    g.events.seed = 7;
    g.progress.credits = 1_000_000_000;
    let page = |g: &Garage, car: usize, graded: bool| {
        let mut h = g.clone();
        h.current = Some(car);
        let d = Desk::open(&shop, &h).unwrap();
        let m = model(&shop, &h, &d, &[], graded.then_some(&str::to_string), Units::Us);
        assert_eq!(m.refused, None);
        (d, m)
    };
    let rows = |m: &menu::gtauto::Model| m.rows().cloned().collect::<Vec<_>>();
    assert!(rows(&page(&g, 0, false).1).iter().all(|r| r.grade == Grade::Standard), "the option off");
    let mut bought = 0;
    for day in (0..60).step_by(10) {
        g.progress.day = day;
        let (d, m) = page(&g, 0, true);
        assert_eq!(m.days, Some(10));
        let stock = |r: &menu::gtauto::PartRow| matches!(r.key.which, Which::Stock(_));
        for r in rows(&m).into_iter().filter(|r| stock(r) && r.state == State::ForSale) {
            assert!(!r.mods.is_empty() && !r.serial.is_empty() && r.price > 0, "{r:?}");
            let was = g.progress.credits;
            let buy = Outcome::Buy { key: r.key.clone(), fit: true, body: 1 };
            assert!(!r.for_good, "a graded part comes off again: {r:?}");
            g.gtauto(&shop, &d, &buy).unwrap();
            assert_eq!(g.progress.credits, was - r.price);
            let p = g.cars[0].parts.last().unwrap().clone();
            assert_eq!((p.serial().unwrap(), p.paid, p.origin), (r.serial.clone(), Some(r.price), Origin::Shop));
            assert!(g.cars[0].graded_on.contains(&p.id));
            assert!(g.gtauto(&shop, &d, &buy).is_err(), "sold out");
            // the page shows the car as the row said it would be
            let now = rows(&page(&g, 0, true).1).into_iter().find(|x| x.key.which == Which::Owned(p.id)).unwrap();
            assert_eq!((now.state, &now.mods), (State::Fitted, &r.mods));
            bought += 1;
        }
        // whatever is on is of the stage fitted
        for id in &g.cars[0].graded_on {
            let (_, p) = g.part(*id).unwrap();
            let on = shop.fitted(&g.cars[0], kind_of(&p.kind).unwrap()).unwrap().unwrap();
            let kit = p.grade() == career::parts::Grade::Kit;
            assert!(on == p.stage || (kit && on > 0 && on < p.stage), "{} {on}", p.kind);
        }
    }
    assert!(bought > 20, "{bought}");
    // a page on the same model of car offers the ones that are off, and fitting one moves it
    let (d, m) = page(&g, 2, true);
    let mine: Vec<_> =
        rows(&m).into_iter().filter(|r| r.grade != Grade::Standard && r.state == State::Owned).collect();
    assert!(!mine.is_empty());
    // what is on the first car is not listed
    for id in &g.cars[0].graded_on {
        assert!(!rows(&m).iter().any(|r| r.key.which == Which::Owned(*id)), "{id} is on another car");
    }
    for r in &mine {
        let Which::Owned(id) = r.key.which else { panic!("{r:?}") };
        assert_eq!(g.part(id).unwrap().0, At::Car(0));
        g.gtauto(&shop, &d, &Outcome::Fit(r.key.clone())).unwrap();
        assert_eq!(g.part(id).unwrap().0, At::Car(2));
        assert!(g.cars[2].graded_on.contains(&id) && !g.cars[0].graded_on.contains(&id));
        // what is on a car neither moves nor sells
        assert!(g.move_part(&shop, 0, id).is_err() && g.sell_part(&shop, 2, id).is_err());
    }
    // one that came off again sells for at most a quarter of what was paid
    let r = &mine[0];
    let (kind, Which::Owned(id)) = (kind_of(&r.key.kind).unwrap(), r.key.which.clone()) else { panic!() };
    g.fit_stock(&shop, 2, kind).unwrap();
    let (was, paid) = (g.progress.credits, g.part(id).unwrap().1.paid.unwrap());
    let got = g.sell_part(&shop, 2, id).unwrap();
    assert!(got > 0 && got <= paid / 4, "{got} of {paid}");
    assert_eq!((g.progress.credits, g.part(id)), (was + got, None));
    assert_eq!(file::decode(&file::encode(&g)).unwrap(), g, "the save");
    // an NA tune takes the turbo off, and with it the turbo's modifiers
    let mut g = Garage::test(&["gt2-nr33n"]);
    let id = g.cars[0].id.clone();
    let offers = |k: &str| shop.offers(&id).unwrap().iter().any(|o| o.item.kind().id == k);
    if !(offers("turbo") && offers("na_tune")) {
        let all = shop.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id));
        let both = all.into_iter().find(|c| {
            let o = shop.offers(c).unwrap_or_default();
            let has = |k: &str| o.iter().any(|o| o.item.kind().id == k && o.item.stage() == 1);
            has("turbo") && has("na_tune")
        });
        g = Garage::test(&[both.expect("a car offered both").as_str()]);
    }
    g.progress.credits = 1_000_000;
    let b = career::parts::brand("SH").unwrap();
    let m = career::parts::roll(b, "turbo", 1, &|_| 5).unwrap();
    g.give_graded(&shop, 0, &career::parts::serial("turbo", 1, &m).unwrap(), (Origin::Prize, None), true).unwrap();
    assert!(!g.cars[0].totals().is_empty());
    let na = cardb::shop::Item::of("na_tune", 1).unwrap();
    g.buy_part(&shop, 0, na, game::garage::shop::Buy::Fit, 1).unwrap();
    assert!(g.cars[0].totals().is_empty() && g.cars[0].graded_on.is_empty());
}

/// A graded part of a kind that stays on comes off again, and what Standard part was under it is back: none, or the best
/// one owned. A Standard one bought while it is on goes under it, or over it when it is to be fitted.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_graded_part_comes_off_a_kind_that_stays_on() {
    use game::garage::parts::Origin;
    use game::garage::shop::{Buy, Refusal};
    use cardb::shop::{Item, kind_of};
    let shop = Shop::open(&roots()).unwrap();
    let kind = kind_of("weight_reduction").unwrap();
    let wr = |n| Item::of("weight_reduction", n).unwrap();
    let b = career::parts::brand("VA").unwrap();
    let graded = |n| {
        let m = career::parts::roll(b, "weight_reduction", n, &|_| 9).unwrap();
        career::parts::serial("weight_reduction", n, &m).unwrap()
    };
    for id in ["gt2-nr33n", "gt3-am0006", "gt4-cizt0001"] {
        let mut g = Garage::test(&[id]);
        g.progress.credits = 10_000_000;
        let on = |g: &Garage| shop.fitted(&g.cars[0], kind).unwrap().unwrap();
        let kg = |g: &Garage| shop.figures(&g.cars[0]).unwrap().mass_kg.unwrap();
        let stock = kg(&g);
        g.give_graded(&shop, 0, &graded(1), (Origin::Prize, None), true).unwrap();
        assert!(on(&g) == 1 && kg(&g) < stock, "{id}");
        // it does not stand in for the Standard stage 1 that stage 2 wants
        assert!(matches!(g.buy_part(&shop, 0, wr(2), Buy::Fit, 1), Err(Refusal::Needs(_))), "{id}");
        g.fit_stock(&shop, 0, kind).unwrap();
        assert_eq!((on(&g), kg(&g)), (0, stock), "{id}");
        assert!(matches!(g.fit_stock(&shop, 0, kind), Err(Refusal::ForGood(_))), "{id}");
        // bought only, under the graded one
        let part = g.cars[0].parts[0].id;
        g.fit_graded(&shop, 0, part).unwrap();
        let with = kg(&g);
        g.buy_part(&shop, 0, wr(1), Buy::Only, 1).unwrap();
        assert_eq!((g.cars[0].graded_on.as_slice(), kg(&g)), (&[part][..], with), "{id}");
        g.fit_stock(&shop, 0, kind).unwrap();
        let under = kg(&g);
        assert!(on(&g) == 1 && g.cars[0].graded_on.is_empty() && under > with && under < stock, "{id}");
        // the Standard part never comes off or sells
        assert!(g.fit_part(&shop, 0, wr(1)).is_err(), "{id}");
        let std = g.cars[0].parts.iter().find(|p| p.make.is_none()).unwrap().id;
        assert!(g.sell_part(&shop, 0, std).is_err(), "{id}");
        // and one bought to be fitted takes the graded one off
        g.fit_graded(&shop, 0, part).unwrap();
        g.buy_part(&shop, 0, wr(2), Buy::Fit, 1).unwrap();
        assert!(on(&g) == 2 && g.cars[0].graded_on.is_empty(), "{id}");
        g.sell_part(&shop, 0, part).unwrap();
    }
}

/// Every kit's pieces won, then put on a car of each title from the Kits page: those that fit go on (at the stage the car
/// is offered), the page says how many are on, the whole kit has its bonuses, and the save and a race keep it all.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn kits_go_on_from_their_page() {
    use career::parts::{Effect, Grade as G, kit, prize::Won};
    use menu::gtauto::Which;
    let shop = Shop::open(&roots()).unwrap();
    for id in ["gt2-nr33n", "gt1-dch2n", "gt3-am0006", "gt4-cizt0001"] {
        let mut g = Garage::test(&[if shop.record(id).is_ok() { id } else { "gt2-nr33n" }]);
        let page = |g: &Garage| {
            let mut h = g.clone();
            h.current = Some(0);
            let d = Desk::open(&shop, &h).unwrap();
            let m = model(&shop, &h, &d, &[], Some(&str::to_string), Units::Us);
            assert_eq!(m.refused, None);
            (d, m)
        };
        let kits = |g: &Garage| page(g).1.kits;
        let none = kits(&g);
        assert_eq!(none.len(), 22);
        assert!(none.iter().all(|r| r.key.which == Which::Owned(0) || matches!(r.key.which, Which::Stock(_))));
        for (id, _, p) in kit::pieces() {
            g.win_part(&Won { kind: p.kind, stage: p.stage, make: id.make().unwrap(), keep: None }).unwrap();
        }
        let mut whole = Vec::new();
        for (k, kit) in kit::KITS.iter().enumerate() {
            let mut on = 0;
            for p in kit.pieces {
                let (d, _) = page(&g);
                let row = kits(&g).into_iter().find(|r| r.key.kind == p.kind && r.sub.starts_with(kit.name)).unwrap();
                if row.state != State::Owned {
                    assert!(matches!(&row.state, State::Blocked(w) if w.contains("does not fit")), "{id} {row:?}");
                    continue;
                }
                g.gtauto(&shop, &d, &Outcome::Fit(row.key.clone())).unwrap_or_else(|e| panic!("{id} {}: {e}", row.name));
                on += 1;
                let now = kits(&g).into_iter().find(|r| r.serial == row.serial).unwrap();
                assert_eq!(now.state, State::Fitted, "{id} {}", row.name);
                let title = now.kit.unwrap().title;
                assert!(title.contains(&format!("{on} of {} on", kit.pieces.len())), "{id}: {title}");
            }
            if on == kit.pieces.len() {
                whole.push(kit.name);
                // what the pieces cost is gone
                let t = g.cars[0].totals();
                if kit.name == "Halcyon" {
                    assert_eq!((t.get(Effect::AllTorque), t.get(Effect::PeakPower)), (300, 1000), "{id}");
                }
            }
            let w = shop.work(&g.cars[0]).unwrap();
            assert!(w.spec(&shop, &g.cars[0]).is_ok(), "{id} {k}");
            assert_eq!(file::decode(&file::encode(&g)).unwrap(), g, "{id}: the save");
        }
        assert!(g.graded_parts().all(|(_, p, _)| p.grade() == G::Kit));
        println!("{id}: whole kits {whole:?}");
        assert!(!whole.is_empty(), "{id}");
    }
}
