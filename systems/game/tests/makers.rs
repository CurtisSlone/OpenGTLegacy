//! The makers of every part outside the engine on the installed content: what GT Auto sells with
//! them, that no car is left without a part it was offered before, and that everything comes off again.

use std::path::PathBuf;

use career::parts::{self, Grade, Make, makers, vendor};
use game::garage::gtauto::{Desk, model};
use game::garage::parts::Origin;
use game::garage::shop::{Buy, DIRT, Refusal, Shop};
use game::garage::{Garage, file};
use menu::garage::Units;
use menu::gtauto::{Model, PartRow, State};
use cardb::RaceSpec;
use cardb::shop::{Item, kind_of};

fn roots() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    ["gt2", "gt1", "gt3", "gt4"]
        .map(|t| PathBuf::from(&home).join(".cache/gt-legacy/ovol").join(t))
        .into_iter()
        .filter(|p| p.is_dir())
        .collect()
}

fn shop(on: bool) -> Shop {
    Shop::open(&roots()).unwrap().rally_tires(true).maker_stages(true).engine_vendors(true).part_kinds(true).part_makers(on)
}

fn garage(cars: &[&str], seed: u64) -> Garage {
    let mut g = Garage::test(cars);
    g.progress.credits = 1_000_000_000_000;
    g.events.seed = seed;
    g
}

fn page(shop: &Shop, g: &Garage) -> Model {
    let d = Desk::open(shop, g).unwrap();
    let m = model(shop, g, &d, &[], Some(&str::to_string), Units::Us);
    assert_eq!(m.refused, None);
    m
}

fn rows<'a>(m: &'a Model, kind: &str) -> Vec<&'a PartRow> {
    m.kind(kind).unwrap().1.rows.iter().collect()
}

/// The serial of `body`, its last character found.
fn whole(body: &str) -> String {
    let mut all = "0123456789ABCDEFGHJKMNPQRSTVWXYZ".chars().map(|c| format!("{body}{c}"));
    all.find(|s| parts::decode(s).is_ok()).unwrap_or_else(|| panic!("{body}"))
}

fn spec(shop: &Shop, g: &Garage, car: usize) -> RaceSpec {
    shop.work(&g.cars[car]).unwrap().spec(shop, &g.cars[car]).unwrap()
}

/// `b`'s part with its house style and no bonus.
fn plain(b: &parts::table::Brand, kind: &str, stage: u8) -> Make {
    vendor::of_bonuses(b, kind, stage, "").unwrap()
}

/// Road, race and rally cars of every title.
const CARS: [&str; 7] = ["gt2-nr33n", "gt2-h2cnr", "gt3-am0006", "gt4-cizt0001", "gt1-car-058", "gt2-dcphn", "gt4-peug0002"];

fn cars() -> Vec<&'static str> {
    let s = shop(true);
    CARS.into_iter().filter(|c| s.offers(c).is_ok()).collect()
}

/// Each stage a car is offered has every Budget and Club maker, GT2's own are not sold, and the stock there was comes as it
/// did: the same makers on the same days with the same bonuses.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_part_is_sold_by_its_makers() {
    let (now, before) = (shop(true), shop(false));
    for (n, car) in cars().into_iter().enumerate() {
        let mut g = garage(&[car], n as u64 + 1);
        g.progress.day = 40 + n as u32 * 10;
        let t = std::time::Instant::now();
        let m = page(&now, &g);
        let took = t.elapsed();
        let t = std::time::Instant::now();
        page(&before, &g);
        println!("{car}: the page in {took:?}, without the makers {:?}", t.elapsed());
        for o in now.offers(car).unwrap() {
            let (kind, stage) = (o.item.kind().id, o.item.stage());
            let all = rows(&m, kind);
            let standard = all.iter().any(|r| r.key.stage == stage && r.grade == menu::gtauto::Grade::Standard);
            assert_eq!(standard, kind == "racing_modification", "{car} {kind} {stage}");
            assert_eq!(now.sells_standard(o.item), kind == "racing_modification");
            if kind == "racing_modification" {
                continue;
            }
            assert!(matches!(g.buy_part(&now, 0, o.item, Buy::Fit, 1), Err(Refusal::NotOffered(_))));
            for b in makers::makers(kind, stage).iter().filter(|b| matches!(b.grade, Grade::Budget | Grade::Club)) {
                let r = all.iter().find(|r| r.key.stage == stage && r.maker == b.name);
                assert_eq!(r.map(|r| &r.state), Some(&State::ForSale), "{car} {kind} {stage} {}", b.name);
            }
        }
        // the old stock, part by part
        let (a, b) = (g.stock_for(&now, 0).unwrap(), g.stock_for(&before, 0).unwrap());
        for s in b {
            assert!(a.contains(&makers::today(s.clone())), "{s:?}");
        }
        let one_off = |v: &[parts::stock::Stocked]| v.iter().find(|s| s.make.one_off.is_some()).cloned();
        assert_eq!(one_off(&a), one_off(&g.stock_for(&before, 0).unwrap()));
    }
}

/// Everything a car was offered before can still be had on any day, in any order, and what asked for a Standard part
/// first takes a maker's.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn there_is_no_dead_end() {
    let now = shop(true);
    let free = Shop::open(&roots()).unwrap();
    let every: Vec<String> = free.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id)).step_by(23).collect();
    let mut n = 0;
    for car in cars().into_iter().map(str::to_string).chain(every) {
        let Ok(offers) = now.offers(&car) else { continue };
        for (day, rev) in [(3, false), (1234, true)] {
            let mut g = garage(&[&car], 7);
            g.progress.day = day;
            let mut items: Vec<Item> = offers.iter().map(|o| o.item).filter(|i| *i != Item::RACING_MODIFICATION).collect();
            if rev {
                items.reverse();
            }
            for i in items {
                let (kind, stage) = (i.kind().id, i.stage());
                let of = |b: &str| parts::brand(b).unwrap().grade == Grade::Budget;
                let all = g.stock_for(&now, 0).unwrap();
                // (a turbo and an NA tune are climbed: the maker of the first stage)
                let s = all.iter().find(|s| s.kind == kind && s.stage == stage && of(&s.make.brand));
                let s = s.unwrap_or_else(|| panic!("{car} {kind} {stage}"));
                let serial = parts::serial(kind, stage, &s.make).unwrap();
                let climbs = matches!(kind, "turbo" | "na_tune");
                match g.buy_graded(&now, 0, &serial, Buy::Fit) {
                    Ok(_) => n += 1,
                    Err(Refusal::Stages { .. }) if climbs && rev => {}
                    Err(e) => panic!("{car} {serial}: {e}"),
                }
            }
            if offers.iter().any(|o| o.item == Item::RACING_MODIFICATION) {
                // (it asks for a stage 3 on the car: the stages were bought from the top)
                if rev {
                    let need = g.buy_part(&now, 0, Item::RACING_MODIFICATION, Buy::Fit, 1);
                    assert!(matches!(need, Err(Refusal::Needs(_) | Refusal::NoBody(_))), "{car} {need:?}");
                    let three = g.cars[0].parts.iter().find(|p| p.kind == "weight_reduction" && p.stage == 3).unwrap().id;
                    g.fit_graded(&now, 0, three).unwrap();
                }
                // (a car with no body for it has none without the makers either)
                match g.buy_part(&now, 0, Item::RACING_MODIFICATION, Buy::Fit, 1) {
                    Ok(_) => assert!(matches!(g.fit_stock(&now, 0, Item::RACING_MODIFICATION.kind()), Err(Refusal::ForGood(_)))),
                    Err(Refusal::NoBody(_)) => {}
                    Err(e) => panic!("{car}: {e}"),
                }
            }
            assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
        }
        // without a weight reduction the racing modification still asks for one
        if offers.iter().any(|o| o.item == Item::RACING_MODIFICATION) {
            let mut g = garage(&[&car], 7);
            let e = g.buy_part(&now, 0, Item::RACING_MODIFICATION, Buy::Fit, 1);
            assert!(matches!(e, Err(Refusal::Needs(_))), "{car} {e:?}");
        }
    }
    println!("{n} parts bought");
}

/// Every part, GT2's own and each maker's, comes off and leaves the car exactly as it was; it sells then, and a maker's
/// moves to another car.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn everything_comes_off_again() {
    let now = shop(true);
    for car in cars() {
        let mut g = garage(&[car, car], 3);
        let was = (spec(&now, &g, 0), now.setup(&g.cars[0]).unwrap());
        for o in now.offers(car).unwrap() {
            let (kind, stage) = (o.item.kind(), o.item.stage());
            if o.item == Item::RACING_MODIFICATION {
                continue;
            }
            let back = |g: &mut Garage, what: &str| {
                assert!(g.fit_stock(&now, 0, kind).is_ok(), "{car} {what}");
                assert!(spec(&now, g, 0) == was.0, "{car} {what}: {:?} {:?}", spec(&now, g, 0).gearbox, was.0.gearbox);
                let now = now.setup(&g.cars[0]).unwrap();
                // (but for GT2's note of what gears were last filled in for, its auto level and final drive: 0x7B to 0x7D)
                let moved: Vec<_> = (0..now.len()).filter(|&i| now[i] != was.1[i] && !(0x7B..=0x7D).contains(&i)).map(|i| (i, was.1[i], now[i])).collect();
                assert!(moved.is_empty(), "{car} {what}: {moved:?}");
            };
            if !g.cars[0].owns_standard(o.item) && now.fitted(&g.cars[0], kind).unwrap() != Some(stage) {
                let id = g.give_standard(&now, 0, o.item, true).unwrap();
                assert!(now.fitted(&g.cars[0], kind).unwrap() == Some(stage));
                assert!(g.sell_part(&now, 0, id).is_err(), "{car}: it is on the car");
                back(&mut g, &format!("{} {stage}", kind.id));
                g.fit_part(&now, 0, o.item).unwrap();
                back(&mut g, "a second time");
                assert!(g.sell_part(&now, 0, id).unwrap() > 0);
            }
            let engine = vendor::vendors().filter(|b| b.key == "SH" && !matches!(kind.id, "turbo" | "na_tune"));
            let engine = engine.filter(|_| parts::table::family(kind.id) == Some(parts::Family::Engine));
            for b in makers::makers(kind.id, stage).into_iter().chain(engine) {
                let serial = parts::serial(kind.id, stage, &vendor::roll(b, kind.id, stage, &|w| w.len() as u64 * 7_919).unwrap()).unwrap();
                let id = g.give_graded(&now, 0, &serial, (Origin::Shop, Some(500)), true).unwrap_or_else(|e| panic!("{car} {serial}: {e}"));
                assert!(g.move_part(&now, 1, id).is_err());
                back(&mut g, &serial);
                g.move_part(&now, 1, id).unwrap();
                g.fit_graded(&now, 1, id).unwrap();
                g.fit_stock(&now, 1, kind).unwrap();
                g.move_part(&now, 0, id).unwrap();
                assert!(g.sell_part(&now, 0, id).unwrap() > 0);
            }
        }
    }
}

/// A car from before the makers: its Standard parts show, its weight reduction comes off now, stage by stage.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn an_old_car_keeps_its_parts() {
    let (now, before) = (shop(true), shop(false));
    let mut g = garage(&["gt2-nr33n"], 3);
    let bare = spec(&now, &g, 0);
    for (kind, stage) in [("weight_reduction", 1), ("weight_reduction", 2), ("port_polish", 1), ("brakes", 1), ("asc", 1)] {
        g.buy_part(&before, 0, Item::of(kind, stage).unwrap(), Buy::Fit, 1).unwrap();
    }
    let full = spec(&now, &g, 0);
    let weight = kind_of("weight_reduction").unwrap();
    assert!(matches!(g.fit_stock(&before, 0, weight), Err(Refusal::ForGood(_))));
    let saved = file::encode(&g);
    let standard = |g: &Garage| -> Vec<(u8, State, bool)> {
        let m = page(&now, g);
        let v = rows(&m, "weight_reduction").into_iter().filter(|r| r.grade == menu::gtauto::Grade::Standard);
        v.map(|r| (r.key.stage, r.state.clone(), r.sell.is_some())).collect()
    };
    assert_eq!(standard(&g), [(0, State::Owned, false), (1, State::Owned, true), (2, State::Fitted, false)]);
    g.fit_part(&now, 0, Item::of("weight_reduction", 1).unwrap()).unwrap();
    assert!(spec(&now, &g, 0).body.weight.0 > full.body.weight.0);
    for kind in ["weight_reduction", "port_polish", "brakes", "asc"] {
        g.fit_stock(&now, 0, kind_of(kind).unwrap()).unwrap();
    }
    assert!(spec(&now, &g, 0) == bare);
    assert_eq!(standard(&g), [(0, State::Fitted, false), (1, State::Owned, true), (2, State::Owned, true)]);
    let back = file::decode(&saved).unwrap();
    assert!(file::encode(&back) == saved && spec(&now, &back, 0) == full);
}

/// A traction control works once it is fitted, GT2's own and a maker's, on GT2's cars and the other titles'; what the
/// player set stays, taking it off ends it, and with the switch off it is GT2's: fitted and off.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_traction_control_comes_on_with_its_part() {
    use cardb::settings::Setting;
    let (on, off) = (shop(true).traction_on(true), shop(true));
    let tcs = kind_of("tcs").unwrap();
    let level = |shop: &Shop, g: &Garage| {
        let w = shop.work(&g.cars[0]).unwrap();
        w.rows(shop, &g.cars[0]).unwrap().read(&w.tune, Setting::Tcs).unwrap().first().map(|r| (r.value, r.min, r.max))
    };
    for car in ["gt2-nr33n", "gt4-mits0027"] {
        let serial = {
            let b = makers::makers("tcs", 1)[0];
            parts::serial("tcs", 1, &vendor::roll(b, "tcs", 1, &|_| 0).unwrap()).unwrap()
        };
        for graded in [false, true] {
            let fit = |shop: &Shop| {
                let mut g = garage(&[car], 3);
                if graded {
                    g.give_graded(shop, 0, &serial, (Origin::Shop, Some(1)), true).unwrap();
                } else {
                    g.give_included(shop, 0).unwrap();
                    g.buy_part(&shop_before(), 0, Item::of("tcs", 1).unwrap(), Buy::Only, 1).unwrap();
                    g.fit_part(shop, 0, Item::of("tcs", 1).unwrap()).unwrap();
                }
                g
            };
            let was = level(&off, &fit(&off)).unwrap();
            let works = |shop: &Shop, g: &Garage| spec(shop, g, 0).assists.tcs_level > 0;
            assert!(was.0 <= was.1 && !works(&off, &fit(&off)), "{car} {graded}: {was:?}");
            let mut g = fit(&on);
            let now = level(&on, &g).unwrap();
            println!("{car} graded {graded}: {was:?} -> {now:?}");
            assert_eq!((now.1, now.2), (was.1, was.2));
            assert!(works(&on, &g), "{car} {graded}: {now:?}");
            assert_eq!(now.0, (now.1 + now.2 + 1) / 2, "{car} {graded}: {now:?}");
            // the switch changes nothing on a car that has its set-up already
            assert_eq!(level(&off, &g), Some(now));
            g.fit_stock(&on, 0, tcs).unwrap();
            assert_eq!(level(&on, &g), None, "{car} {graded}");
        }
    }
}

/// GT Auto before the makers: it sells GT2's own parts.
fn shop_before() -> Shop {
    shop(false)
}

/// A rally goes on a maker's dirt tires, and no tire has another compound than it says.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_cheapest_dirt_tires_go_to_a_rally() {
    let now = shop(true);
    for b in makers::makers("tires", DIRT) {
        let mut g = garage(&["gt2-nr33n"], 3);
        let serial = parts::serial("tires", DIRT, &vendor::roll(b, "tires", DIRT, &|_| 0).unwrap()).unwrap();
        g.give_graded(&now, 0, &serial, (Origin::Shop, Some(1)), false).unwrap();
        let tires = kind_of("tires").unwrap();
        let rally = now.for_race(&g.cars[0], true).unwrap();
        assert_eq!(now.fitted(&rally, tires).unwrap(), Some(DIRT));
        assert_eq!(rally.graded_on.len(), 1);
        assert_eq!(now.fitted(&now.for_race(&rally, false).unwrap(), tires).unwrap(), Some(0));
    }
    for (stage, b) in (1..=7).flat_map(|s| makers::makers("tires", s).into_iter().map(move |b| (s, b))) {
        let mut g = garage(&["gt2-nr33n"], 3);
        g.give_standard(&now, 0, Item::of("tires", stage).unwrap(), true).unwrap();
        let own = spec(&now, &g, 0);
        let serial = parts::serial("tires", stage, &vendor::roll(b, "tires", stage, &|_| 9).unwrap()).unwrap();
        g.give_graded(&now, 0, &serial, (Origin::Shop, Some(1)), true).unwrap();
        let mut with = spec(&now, &g, 0);
        assert!(with != own, "{serial}");
        with.tire_scales = own.tire_scales;
        assert!(with == own, "{serial} changes more than what its rubber does");
    }
}

/// Every maker's house style changes something on the cars, over GT2's cars: on how many it does not (the electronics'
/// values are small whole numbers).
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_style_is_felt() {
    let now = shop(true);
    let cars: Vec<String> = now.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id)).step_by(31).collect();
    let mut none = Vec::new();
    for (kind, stage) in makers::parts() {
        let item = Item::of(kind, stage).unwrap();
        for b in makers::makers(kind, stage) {
            let (mut same, mut of) = (0, 0);
            for id in cars.iter().filter(|id| now.offers(id).is_ok_and(|o| o.iter().any(|o| o.item == item))) {
                let mut g = garage(&[id], 3);
                g.give_standard(&now, 0, item, true).unwrap();
                let own = spec(&now, &g, 0);
                let mut s = own.clone();
                game::garage::parts::fit(&mut s, &parts::Totals::of([(kind, &plain(b, kind, stage))].into_iter()));
                // (the weight alone is not the style of an electronic part)
                if b.family == parts::Family::Electronics {
                    s.body.weight = own.body.weight;
                }
                // (a wider setting is the settings page's)
                let wider = parts::Totals::of([(kind, &plain(b, kind, stage))].into_iter()).range(parts::RangeOf::Brakes) > 0;
                (same, of) = (same + usize::from(s == own && !wider), of + 1);
                if b.family == parts::Family::Electronics && of == 1 {
                    let show = |s: &RaceSpec| format!("{:?} {:?} {:?}", s.part_scales.electronics, s.brakes.balance, s.assists);
                    println!("{kind} {} on {id}: {} to {}", b.name, show(&own), show(&s));
                }
            }
            if same > 0 {
                println!("{kind} {stage} {}: nothing on {same} of {of} cars", b.name);
            }
            if of > 0 && same == of {
                none.push(format!("{kind} {stage} {}", b.name));
            }
        }
    }
    assert!(none.is_empty(), "{none:?}");
}

/// Two and three parts of one maker say so and give what they say; parts from before the makers do not.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn matching_parts_say_so() {
    let now = shop(true);
    let mut g = garage(&["gt2-nr33n"], 3);
    let kit = |g: &Garage, kind: &str| {
        let m = page(&now, g);
        m.kind(kind).unwrap().1.on().unwrap().kit.clone()
    };
    let give = |g: &mut Garage, s: &str| g.give_graded(&now, 0, &whole(s), (Origin::Prize, None), true).unwrap();
    give(&mut g, "BK-FD0-T50-2-");
    assert_eq!(kit(&g, "final_drive"), None);
    give(&mut g, "BK-CH1-T50-2-");
    assert_eq!(kit(&g, "clutch").unwrap().title, "Brakkel on the car: 1");
    give(&mut g, "BK-FW1-T50-2-");
    let k = kit(&g, "clutch").unwrap();
    assert_eq!((k.title.as_str(), k.bonuses[0].0.as_str()), ("Brakkel on the car: 2", "2 parts: Response +1.5%, Shift time -1.5%"));
    give(&mut g, "RG-AC0-W00-2-");
    give(&mut g, "RG-TC0-W00-2-");
    let k = kit(&g, "asc").unwrap();
    assert_eq!(k.title, "Regelhorst on the car: 2");
    assert_eq!(k.bonuses[0].0, "2 parts: Earlier +10.0%");
    // (a car has one set of tires)
    give(&mut g, "SM-TSS-250-2-");
    assert_eq!(kit(&g, "tires"), None);
    // (a wider range is no bonus for a match)
    give(&mut g, "KJ-BC0-M50-2-");
    assert_eq!(kit(&g, "brake_controller"), None);
    give(&mut g, "KJ-AC0-E50-2-");
    assert!(kit(&g, "brake_controller").unwrap().bonuses[0].0.contains("+6.0%"));
}

/// A part that came off while the makers were on is an owned part without them (the Graded parts option turned off).
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_part_that_came_off_goes_on_again_without_the_makers() {
    let (now, before) = (shop(true), shop(false));
    let mut g = garage(&["gt2-nr33n"], 3);
    let all = [("weight_reduction", 1), ("weight_reduction", 2), ("port_polish", 1)].map(|(k, s)| Item::of(k, s).unwrap());
    for i in all {
        g.buy_part(&before, 0, i, Buy::Fit, 1).unwrap();
    }
    let full = spec(&before, &g, 0);
    let state = |g: &Garage, i: Item| {
        let m = page(&before, g);
        let r = rows(&m, i.kind().id).into_iter().find(|r| r.key.stage == i.stage() && r.grade == menu::gtauto::Grade::Standard);
        r.map(|r| r.state.clone())
    };
    assert_eq!(all.map(|i| state(&g, i)), [Some(State::Under), Some(State::Fitted), Some(State::Fitted)]);
    // the first stage over the second, and everything off
    g.fit_part(&now, 0, all[0]).unwrap();
    assert_eq!([state(&g, all[0]), state(&g, all[1])], [Some(State::Fitted), Some(State::Owned)]);
    for k in ["weight_reduction", "port_polish"] {
        g.fit_stock(&now, 0, kind_of(k).unwrap()).unwrap();
    }
    assert_eq!(all.map(|i| state(&g, i)), [const { Some(State::Owned) }; 3]);
    let id = g.cars[0].parts.iter().find(|p| p.kind == "port_polish").unwrap().id;
    assert!(g.part_quote(&before, 0, id).unwrap() > 0);
    for i in [all[1], all[2]] {
        g.fit_part(&before, 0, i).unwrap();
        assert!(matches!(g.fit_part(&before, 0, i), Err(Refusal::ForGood(_))));
        assert!(matches!(g.fit_stock(&before, 0, i.kind()), Err(Refusal::ForGood(_))));
    }
    assert!(matches!(g.fit_part(&before, 0, all[0]), Err(Refusal::ForGood(_))));
    assert!(g.part_quote(&before, 0, id).is_err());
    assert!(spec(&before, &g, 0) == full);
}

/// The racing modification takes a stage 3 weight reduction that is on the car, not one that is only owned; another
/// car's dirt tires are no spare, so the same maker sells this one a set.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn each_car_has_its_own_weight_reduction_and_dirt_tires() {
    let now = shop(true);
    let mut g = garage(&["gt2-nr33n", "gt2-nr33n"], 3);
    let buy = |g: &mut Garage, car: usize, kind: &str, stage: u8, maker: &str, how| {
        let s = g.stock_for(&now, car).unwrap().into_iter().find(|s| s.kind == kind && s.stage == stage && s.make.brand == maker);
        let serial = parts::serial(kind, stage, &s.unwrap().make).unwrap();
        g.buy_graded(&now, car, &serial, how).unwrap();
        g.cars[car].parts.last().unwrap().id
    };
    let race = |g: &mut Garage, car: usize| g.buy_part(&now, car, Item::RACING_MODIFICATION, Buy::Fit, 1);
    for (car, maker) in [(0, "BW"), (1, "VC")] {
        let id = buy(&mut g, car, "weight_reduction", 3, maker, Buy::Only);
        assert!(matches!(race(&mut g, car), Err(Refusal::Needs(_))));
        g.fit_graded(&now, car, id).unwrap();
        race(&mut g, car).unwrap();
        assert!(g.fit_stock(&now, car, kind_of("weight_reduction").unwrap()).is_ok());
    }
    buy(&mut g, 0, "tires", DIRT, "PK", Buy::Only);
    buy(&mut g, 1, "tires", DIRT, "PK", Buy::Only);
    // (one set a car)
    assert!(!g.stock_for(&now, 1).unwrap().iter().any(|s| (s.kind, s.stage) == ("tires", DIRT) && s.make.brand == "PK"));
}

/// GT2's AI driver alone on one course with the original part, GT2's top stage and every maker's, on a rear-drive and a
/// front-drive car, on both physics models: the mean of the flying laps. The tires run with
/// GT2's endurance wear. `MAKERS_CARS`, `MAKERS_KINDS` (`kind:stage,...`), `MAKERS_COURSE`, `MAKERS_LAPS`.
#[test]
#[ignore = "needs the installed OVol of the titles; some minutes"]
fn laps_by_maker() {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use profile_classic::input::PadCommand;
    use profile_classic::load::{self, ClassicData, RaceOptions};
    use profile_classic::resources::TireWear;
    use profile_classic::session::{FrameRecord, Runner};
    use modern_core::state::ModernPhysics;
    let var = |n: &str, or: &str| std::env::var(n).unwrap_or_else(|_| or.into());
    let course_name = var("MAKERS_COURSE", "laguna");
    let laps: usize = var("MAKERS_LAPS", "3").parse().unwrap();
    let o = ovol::io::Ovol::shared(&roots()[0]).unwrap();
    let data = ClassicData::read(&o).map_err(|e| e.0).unwrap();
    let course = load::read_course(&o, &course_name).map_err(|e| e.0).unwrap();
    let free = Shop::open(&roots()[..1]).unwrap().engine_vendors(true).part_makers(true);
    if var("MAKERS_CARS", "") == "list" {
        for id in free.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id)) {
            let Ok(o) = free.offers(&id) else { continue };
            let has = |k: &str| o.iter().filter(|o| o.item.kind().id == k).count();
            let s = spec(&free, &Garage::test(&[&id]), 0);
            let all = ["suspension", "brakes", "weight_reduction", "transmission", "lsd", "tires", "asc", "tcs", "brake_controller"].map(has);
            println!("{id} layout {} {all:?} {} kg", s.drivetrain.layout, s.body.weight.0);
        }
        return;
    }
    let time = |g: &Garage, w: &cardb::tune::Tune, kind: &str, modern: bool| -> f64 {
        let code = g.cars[0].gt2_code().unwrap();
        let mut rb = data.free_drive_tuned(code, code, w, &course_name, RaceOptions::default(), 0).map_err(|e| e.0).unwrap();
        rb.tire_wear = if kind == "tires" { TireWear::On(TireWear::ENDURANCE) } else { TireWear::Off };
        game::garage::parts::fit(&mut rb.entries[0].spec, &g.cars[0].totals());
        let mut world = load::build_world(&data.tables, &course, &rb).map_err(|e| e.0).unwrap();
        world.cars.entrant.rows[0].autopilot = true;
        if modern {
            let k = physics::ModernKnobs::default().globals().unwrap();
            modern_core::state::select(&mut world, Some(ModernPhysics::with_globals(120, 0, k)));
        }
        let mut r = Runner::new();
        let (mut lap, mut line, mut got) = (0i16, 0u32, Vec::new());
        for _ in 0..(laps as u32 + 2) * 30 * 300 {
            if r.frame(&mut world, FrameRecord { command: PadCommand::default(), race_held: 0 }).done {
                break;
            }
            let lp = &world.cars.laps.rows[0];
            if lp.lap != lap {
                if lap >= 2 {
                    got.push(lp.line_time.0.saturating_sub(line));
                }
                (lap, line) = (lp.lap, lp.line_time.0);
            }
            if got.len() >= laps {
                break;
            }
        }
        if got.len() < laps { f64::NAN } else { f64::from(got.iter().sum::<u32>()) / laps as f64 / 1000.0 }
    };
    for id in var("MAKERS_CARS", "gt2-n180n,gt2-hiarn").split(',') {
        let offers = free.offers(id).unwrap();
        for word in var("MAKERS_KINDS", "suspension:3,brakes:1,weight_reduction:3,transmission:3,lsd:4,tires:5").split(',') {
            let (kind, stage) = word.split_once(':').unwrap();
            let item = Item::of(kind, stage.parse().unwrap()).unwrap();
            let (kind, stage) = (item.kind().id, item.stage());
            let Some(base) = offers.iter().find(|o| o.item == item).map(|o| i64::from(o.price)) else {
                println!("\n{id} is not offered {kind} {stage}");
                continue;
            };
            let mut fits: Vec<(String, Garage, i64)> = Vec::new();
            let g = garage(&[id], 1);
            fits.push(("Original".into(), g.clone(), 0));
            let mut own = g.clone();
            own.give_standard(&free, 0, item, true).unwrap();
            fits.push(("GT2's part".into(), own, base));
            for b in makers::makers(kind, stage) {
                // (no bonus on a Budget part, and the house style alone on the others: the makers side by side)
                let mut g = g.clone();
                let m = plain(b, kind, stage);
                g.parts_made += 1;
                let p = game::garage::parts::Part { id: g.parts_made, kind: kind.into(), stage, make: Some(m.clone()), origin: Origin::Prize, paid: None };
                g.cars[0].parts.push(p);
                g.fit_graded(&free, 0, g.parts_made).unwrap();
                fits.push((format!("{} ({})", b.name, b.grade.name()), g, parts::price(base, &m)));
            }
            // (the tunes are worked out first: the shop is one thread's)
            let tunes: Vec<_> = fits.iter().map(|(_, g, _)| free.work(&g.cars[0]).unwrap().tune).collect();
            let (next, got) = (AtomicUsize::new(0), Mutex::new(vec![[f64::NAN; 2]; fits.len()]));
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(|| {
                        loop {
                            let k = next.fetch_add(1, Ordering::Relaxed);
                            let Some(f) = fits.get(k / 2) else { return };
                            let t = time(&f.1, &tunes[k / 2], kind, k % 2 == 1);
                            got.lock().unwrap()[k / 2][k % 2] = t;
                        }
                    });
                }
            });
            let got = got.into_inner().unwrap();
            println!("\n{id}, {kind} stage {stage}, {course_name}, mean of {laps} flying laps\npart | price | classic | modern");
            for ((name, _, price), t) in fits.iter().zip(&got) {
                println!("{name} | {price} | {:.2} | {:.2}", t[0], t[1]);
            }
        }
    }
}
