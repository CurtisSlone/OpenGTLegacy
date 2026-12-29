//! A maker's turbos and NA tunes are climbed stage by stage. On the installed content.

use std::path::PathBuf;

use career::parts::{self, Grade, stock::LADDER};
use game::garage::gtauto::{Desk, model};
use game::garage::parts::Origin;
use game::garage::shop::{Buy, Refusal, Shop};
use game::garage::{Garage, file};
use menu::garage::Units;
use menu::gtauto::{Model, Outcome, PartRow, State, Which};
use cardb::shop::{Item, kind_of};

fn roots() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    ["gt2", "gt1", "gt3", "gt4"]
        .map(|t| PathBuf::from(&home).join(".cache/gt-legacy/ovol").join(t))
        .into_iter()
        .filter(|p| p.is_dir())
        .collect()
}

fn shop() -> Shop {
    Shop::open(&roots()).unwrap().maker_stages(true)
}

/// GT2 cars that are offered all three NA tunes.
fn na_cars(shop: &Shop) -> Vec<String> {
    let all = shop.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id));
    all.filter(|c| (1..=3).all(|s| offered(shop, c, "na_tune").contains(&s))).take(3).collect()
}

fn offered(shop: &Shop, id: &str, kind: &str) -> Vec<u8> {
    let all = shop.offers(id).unwrap_or_default();
    all.iter().filter(|o| o.item.kind().id == kind).map(|o| o.item.stage()).collect()
}

fn page(shop: &Shop, g: &Garage, car: usize) -> (Desk, Model) {
    let mut h = g.clone();
    h.current = Some(car);
    let d = Desk::open(shop, &h).unwrap();
    let m = model(shop, &h, &d, &[], Some(&str::to_string), Units::Us);
    assert_eq!(m.refused, None);
    (d, m)
}

fn row<'a>(m: &'a Model, kind: &str, maker: &str, stage: u8) -> Option<&'a PartRow> {
    m.rows().find(|r| r.key.kind == kind && r.maker == maker && r.key.stage == stage)
}

fn serial(brand: &str, kind: &str, stage: u8, roll: u64) -> String {
    let m = parts::roll(parts::brand(brand).unwrap(), kind, stage, &|_| roll).unwrap();
    parts::serial(kind, stage, &m).unwrap()
}

/// A garage of `cars` on a day both engine makers have their NA tunes in stock.
fn both_in(shop: &Shop, cars: &[&str]) -> Garage {
    let mut g = Garage::test(cars);
    g.progress.credits = 1_000_000_000;
    g.events.seed = 11;
    let day = (0..100).map(|p| p * 10).find(|d| {
        g.progress.day = *d;
        let m = page(shop, &g, 0).1;
        ["Shiroku", "Corvane"].iter().all(|b| row(&m, "na_tune", b, 1).is_some_and(|r| r.grade != menu::gtauto::Grade::Kit))
    });
    g.progress.day = day.expect("a day with both");
    g
}

fn buy(shop: &Shop, g: &mut Garage, maker: &str, stage: u8) -> Result<(), Refusal> {
    let (d, m) = page(shop, g, 0);
    let r = m.rows().find(|r| {
        r.key.kind == "na_tune" && r.maker == maker && r.key.stage == stage && matches!(r.key.which, Which::Stock(_))
    });
    let key = r.unwrap_or_else(|| panic!("{maker} {stage} is not sold")).key.clone();
    g.gtauto(shop, &d, &Outcome::Buy { key, fit: true, body: 1 }).map(|_| ())
}

fn needs(maker: &str, stages: &[u8]) -> Result<(), Refusal> {
    Err(Refusal::Stages { maker: maker.into(), stages: stages.into() })
}

/// An example: stage 1 of GT2's own, 2 of one maker, 3 of another. Engine parts have two makers, Shiroku and
/// Corvane (Vallora and Oberlund make chassis parts).
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_maker_is_climbed_stage_by_stage() {
    let shop = shop();
    let cars = na_cars(&shop);
    let mut g = both_in(&shop, &[&cars[0]]);
    g.buy_part(&shop, 0, Item::of("na_tune", 1).unwrap(), Buy::Fit, 1).unwrap();
    // GT2's stage 1 is nobody's, and nothing is bought by a refused step
    let was = g.clone();
    assert_eq!(buy(&shop, &mut g, "Shiroku", 2), needs("Shiroku", &[1]));
    assert_eq!(buy(&shop, &mut g, "Corvane", 3), needs("Corvane", &[1, 2]));
    assert_eq!(g, was);
    let m = page(&shop, &g, 0).1;
    let r = row(&m, "na_tune", "Corvane", 3).unwrap();
    assert_eq!(r.needs, [1, 2]);
    assert_eq!(r.state, State::Blocked("Needs Corvane stage 1 and 2 first.".into()));
    // one maker all the way
    for s in 1..=3 {
        buy(&shop, &mut g, "Shiroku", s).unwrap();
        assert_eq!(shop.fitted(&g.cars[0], kind_of("na_tune").unwrap()).unwrap(), Some(s));
    }
    // the other maker's third wants its first two, and then goes on
    assert_eq!(buy(&shop, &mut g, "Corvane", 3), needs("Corvane", &[1, 2]));
    for s in 1..=3 {
        buy(&shop, &mut g, "Corvane", s).unwrap();
    }
    assert_eq!(g.cars[0].graded_of("na_tune").unwrap().make.as_ref().unwrap().brand, "CV");
    // back on Shiroku's third at once, since its stages are there
    let third = g.cars[0].parts.iter().find(|p| p.stage == 3 && p.serial().is_some_and(|s| s.starts_with("SH"))).unwrap().id;
    g.fit_graded(&shop, 0, third).unwrap();
    // GT2's own stages stay GT2's way
    let mut h = Garage::test(&[&cars[0]]);
    h.progress.credits = 1_000_000;
    h.buy_part(&shop, 0, Item::of("na_tune", 3).unwrap(), Buy::Fit, 1).unwrap();
}

#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_stage_on_its_car_keeps_the_lower_ones() {
    let shop = shop();
    let cars = na_cars(&shop);
    let mut g = both_in(&shop, &[&cars[0], &cars[1]]);
    buy(&shop, &mut g, "Shiroku", 1).unwrap();
    let first = g.cars[0].graded_on[0];
    // on the first car: it does not count for the second
    let third = g.give_graded(&shop, 1, &serial("SH", "na_tune", 2, 9), (Origin::Prize, None), false).unwrap();
    assert_eq!(g.fit_graded(&shop, 1, third), needs("Shiroku", &[1]));
    let locked = page(&shop, &g, 1).1;
    let r = locked.rows().find(|r| r.key.which == Which::Owned(third)).unwrap();
    assert!(r.needs == [1] && matches!(r.state, State::Blocked(_)) && r.sell.is_some(), "{r:?}");
    buy(&shop, &mut g, "Shiroku", 2).unwrap();
    // under the second stage: neither sold nor moved, nor listed for the second car, which is still missing it
    let held = Err(Refusal::Held("Shiroku stage 2".into()));
    assert_eq!(g.sell_part(&shop, 0, first).map(|_| ()), held);
    assert_eq!(g.move_part(&shop, 1, first), held);
    let m = page(&shop, &g, 0).1;
    let r = m.rows().find(|r| r.key.which == Which::Owned(first)).unwrap();
    assert!(r.sell.is_none() && r.note == "Shiroku stage 2 on the car needs it", "{r:?}");
    let m = page(&shop, &g, 1).1;
    assert!(!m.rows().any(|r| r.key.which == Which::Owned(first)));
    // and the second car is sold one of its own, this day, though this day's first one is the first car's
    assert!(m.rows().any(|r| r.key.kind == "na_tune" && r.maker == "Shiroku" && r.key.stage == 1 && r.state == State::ForSale));
    // off the car again: free to go, and the second car takes it along with its second stage
    g.fit_stock(&shop, 0, kind_of("na_tune").unwrap()).unwrap();
    g.fit_graded(&shop, 1, third).unwrap();
    assert!(g.cars[1].parts.iter().any(|p| p.id == first) && !g.cars[0].parts.iter().any(|p| p.id == first));
    assert!(g.sell_part(&shop, 1, first).is_err());
    assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
}

/// A save from before the rule: a maker's third stage alone on the car. It loads as it was, stays on and drives; what the
/// car never had is asked for at the next fit.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_lone_third_stage_stays_on() {
    let before = Shop::open(&roots()).unwrap();
    let shop = shop();
    let cars = na_cars(&shop);
    let mut g = Garage::test(&[&cars[0]]);
    g.progress.credits = 1_000_000_000;
    let id = g.give_graded(&before, 0, &serial("CV", "na_tune", 3, 7), (Origin::Prize, None), true).unwrap();
    let bytes = file::encode(&g);
    let mut g = file::decode(&bytes).unwrap();
    assert_eq!(file::encode(&g), bytes);
    let m = page(&shop, &g, 0).1;
    assert_eq!(m.rows().find(|r| r.key.which == Which::Owned(id)).unwrap().state, State::Fitted);
    assert_eq!(
        shop.figures(&g.cars[0]).unwrap().power_w,
        before.figures(&g.cars[0]).unwrap().power_w,
    );
    // its first stage was never under it, so a loose one can be sold
    let first = g.give_graded(&shop, 0, &serial("CV", "na_tune", 1, 7), (Origin::Prize, None), false).unwrap();
    g.sell_part(&shop, 0, first).unwrap();
    // off, and then not on again without the others, which GT Auto always has
    g.fit_stock(&shop, 0, kind_of("na_tune").unwrap()).unwrap();
    assert_eq!(g.fit_graded(&shop, 0, id), needs("Corvane", &[1, 2]));
    buy(&shop, &mut g, "Corvane", 1).unwrap();
    buy(&shop, &mut g, "Corvane", 2).unwrap();
    g.fit_graded(&shop, 0, id).unwrap();
}

/// Over many careers and periods every maker shown can be climbed to the top on that day, and the other kinds' stock is
/// the one there always was.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_maker_shown_can_be_completed() {
    let (before, shop) = (Shop::open(&roots()).unwrap(), shop());
    let cars = na_cars(&shop);
    let turbo = shop.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id)).find(|c| offered(&shop, c, "turbo").len() >= 3);
    let turbo = turbo.expect("a car offered three turbos");
    let (mut climbed, mut periods) = (0, 0);
    for seed in 0..40u64 {
        let mut g = Garage::test(&[&cars[0], &turbo]);
        g.events.seed = seed * 7919 + 1;
        g.progress.credits = i64::from(u32::MAX) * 100;
        for period in 0..12 {
            g.progress.day = period * 10;
            periods += 1;
            for car in 0..2 {
                let rest = |v: Vec<parts::stock::Stocked>| -> Vec<_> {
                    v.into_iter().filter(|s| !LADDER.contains(&s.kind) || s.make.kit.is_some()).collect()
                };
                assert_eq!(rest(g.stock_for(&shop, car).unwrap()), rest(g.stock()));
                assert_eq!(g.stock_for(&before, car).unwrap(), g.stock());
                let id = g.cars[car].id.clone();
                for kind in LADDER {
                    let all = offered(&shop, &id, kind);
                    for b in ["SH", "CV"] {
                        let brand = parts::brand(b).unwrap();
                        let shown = |g: &Garage| g.stock_for(&shop, car).unwrap().into_iter().any(|s| {
                            s.kind == kind && s.make.brand == b && s.make.grade() != Grade::Kit && all.contains(&s.stage)
                        });
                        if !shown(&g) {
                            continue;
                        }
                        for &stage in &all {
                            let has = g.cars[car].parts.iter().any(|p| p.kind == kind && p.stage == stage && p.make.as_ref().is_some_and(|m| m.brand == b));
                            if has {
                                continue;
                            }
                            let s = g.stock_for(&shop, car).unwrap().into_iter().find(|s| {
                                s.kind == kind && s.stage == stage && s.make.brand == b && s.make.kit.is_none()
                            });
                            // (not sold: one lies with the other car, off it, and this car can have that)
                            let Some(s) = s else {
                                let spare = g.graded_parts().find(|(_, p, m)| p.kind == kind && p.stage == stage && m.brand == b).map(|(_, p, _)| p.id);
                                let spare = spare.filter(|id| !g.cars.iter().any(|c| c.graded_on.contains(id)));
                                let spare = spare.unwrap_or_else(|| panic!("seed {seed} period {period} {id}: no {} {kind} {stage}", brand.name));
                                g.move_part(&shop, car, spare).unwrap();
                                g.fit_graded(&shop, car, spare).unwrap();
                                continue;
                            };
                            g.buy_graded(&shop, car, &parts::serial(kind, stage, &s.make).unwrap(), Buy::Fit).unwrap();
                            // (now and then no further this period: the rest is sold the next one too)
                            if climbed % 3 == 2 {
                                break;
                            }
                        }
                        climbed += 1;
                    }
                }
            }
        }
    }
    println!("{climbed} makers climbed in {periods} periods");
    assert!(climbed > 150, "{climbed}");
}
