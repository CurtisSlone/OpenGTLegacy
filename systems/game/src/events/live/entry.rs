//! Tests of who may enter: prize cars in their own events, the rally rules, and every listed event on every install.

use crate::events::programs::{self, Programs};
use crate::tests::support::roots;

/// Every prize car, the stand-ins too, may enter the event that gives it, as it comes (the Compact Cup gave a Silvia).
/// Left out of the question: the dirt tires, which are bought after. The exceptions, by name, are in the list.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn every_prize_car_may_enter_its_own_event() {
    use crate::events::book::{Book, Facts};
    use crate::garage::shop::Shop;
    use menu::events::Hall;
    const KNOWN: [(&str, &str); 10] = [
        // wanted: the step up to the Amateur League
        ("open-final", "gt2-nr02n"),
        ("open-final", "gt3-ni0105"),
        ("open-final", "gt3-nm0005"),
        // to be decided, both given only where neither GT4 nor GT2 is installed: a New Beetle, which is no hot hatch of
        // the game's tags, and a Spoon Civic, which has no Civic tag
        ("open-hothatch", "gt3-vw0020"),
        ("open-civic", "gt3-sp0001"),
        // wanted: race cars for a long race won
        ("end-roadster", "gt4-mazd0075"),
        ("end-route5", "gt2-a2l7r"),
        ("end-route5", "gt4-audi0003"),
        ("end-motegi", "gt4-hond0061"),
        ("end-trial", "gt2-uf40n"),
    ];
    let programs = Programs::default();
    let book = Book::with(&roots(), &programs);
    let shop = Shop::open(&roots()).unwrap();
    let cars: Vec<String> = programs.named().1.into_iter().map(str::to_string).collect();
    let ask: Vec<_> = cars.iter().map(|id| (id.clone(), None, false, 0)).collect();
    let rows = menu::garage::rows_of(&roots(), &ask);
    let mut out = Vec::new();
    for (id, row) in cars.iter().zip(&rows) {
        let g = crate::garage::Garage::test(&[id]);
        let f = Facts::of(&shop, &g.cars[0], Some(row)).unwrap();
        // (every event listed, whatever is installed: the question is the prize car alone)
        let with = programs.events_with(&|_| true, &|_| true, &|c| c == id);
        for mut e in with.into_iter().filter(|e| e.rewards.prizes.iter().any(|p| p.car == *id)) {
            e.rules.retain(|p| p.name != "tires");
            let h = programs.hall_of(&e.id).unwrap_or(Hall::Open);
            if let Err(why) = book.may_enter_in(h, &e, &g, Some(&f), menu::garage::Units::Metric) {
                println!("{} {id} {} ({} hp): {why}", e.id, row.name, f.power_hp);
                out.push((e.id.trim_start_matches("gtl-event-").to_string(), id.clone()));
            }
        }
    }
    out.sort();
    out.dedup();
    println!("{} prize cars", cars.len());
    let mut known: Vec<_> = KNOWN.iter().map(|(e, c)| (e.to_string(), c.to_string())).collect();
    known.sort();
    assert_eq!(out, known);
}

/// The Amateur rallies are for road cars: every installed race and rally car, also those their records
/// call road cars, is refused for the player and is no opponent; a road car gets in.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_amateur_rallies_take_road_cars_only() {
    use crate::events::book::{Book, Facts};
    use crate::garage::shop::Shop;
    use menu::events::Hall;
    let (book, pool) = (Book::with(&roots(), &Programs::default()), crate::mixed::data::Pool::read(&roots()));
    let shop = Shop::open(&roots()).unwrap();
    let tagged = |c: &crate::mixed::data::PoolCar| c.tags.iter().any(|t| t == "rally" || t == "racecar");
    let raced: Vec<_> = pool.cars.iter().filter(|c| c.race() != Some(false) || tagged(c)).collect();
    let called_road: Vec<_> = raced.iter().filter(|c| c.race() == Some(false)).map(|c| &c.id).collect();
    assert!(
        called_road.iter().any(|c| *c == "gt2-efe2n") && called_road.iter().any(|c| *c == "gt3-ty0140"),
        "{called_road:?}"
    );
    for name in ["dirt", "tarmac", "snow"] {
        let mut e = book.event(&format!("gtl-event-amateur-{name}")).expect("the rally").clone();
        let want = crate::mixed::pick::Wants::of_title(&e, &pool).unwrap();
        // (without the rules that would refuse some of them first)
        e.rules.retain(|p| !matches!(p.name.as_str(), "tires" | "power_max"));
        let enters = |id: &str| {
            let g = crate::garage::Garage::test(&[id]);
            let f = Facts::of(&shop, &g.cars[0], None).ok()?;
            Some(book.may_enter_in(Hall::Amateur, &e, &g, Some(&f), menu::garage::Units::Us))
        };
        let (mut owned, mut bodies) = (0, Vec::new());
        for c in &raced {
            assert!(!want.admits(c), "{name}: {} {} as an opponent", c.id, c.name);
            // (a racing body no garage can hold)
            let Some(why) = enters(&c.id) else {
                bodies.push(&c.id);
                continue;
            };
            owned += 1;
            let known = c.race().is_none() || why == Err("Only for road cars.".into());
            assert!(why.is_err() && known, "{name}: {} {}: {why:?}", c.id, c.name);
        }
        assert!(called_road.iter().all(|id| enters(id).is_some()), "{name}");
        // (GT2's bodies outside its car database, and two of GT4's without figures)
        assert!(bodies.len() < 70, "{name}: {bodies:?}");
        assert_eq!(enters("gt4-mits0027"), Some(Ok(())), "{name}");
        println!("{name}: {} race and rally cars, {owned} of them can be owned, all refused", raced.len());
    }
    for id in &called_road {
        let f = Facts::of(&shop, &crate::garage::Garage::test(&[id]).cars[0], None).unwrap();
        println!("{id}: a road car by its record, {} hp as entered", f.power_hp);
    }
}

/// The Professional rallies take road cars and rally cars: no other race car gets in, the player's or an opponent.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_professional_rallies_take_no_circuit_race_car() {
    use crate::events::book::{Book, Facts};
    use crate::garage::shop::Shop;
    use menu::events::Hall;
    let (book, pool) = (Book::with(&roots(), &Programs::default()), crate::mixed::data::Pool::read(&roots()));
    let shop = Shop::open(&roots()).unwrap();
    let rally = |c: &crate::mixed::data::PoolCar| c.tags.iter().any(|t| t == "rally");
    for name in ["dirt", "tarmac", "snow"] {
        let mut e = book.event(&format!("gtl-event-pro-{name}")).expect("the rally").clone();
        let want = crate::mixed::pick::Wants::of_title(&e, &pool).unwrap();
        // (without the rules that would refuse some of them first)
        e.rules.retain(|p| !matches!(p.name.as_str(), "tires" | "power_max"));
        let enters = |id: &str| {
            let g = crate::garage::Garage::test(&[id]);
            let f = Facts::of(&shop, &g.cars[0], None).ok()?;
            Some(book.may_enter_in(Hall::Professional, &e, &g, Some(&f), menu::garage::Units::Us))
        };
        let (mut circuit, mut rallies) = (0, 0);
        // (GT2 has a record that is no car: no maker, so no tag, and no lap, so it is never drawn)
        let car = |c: &&crate::mixed::data::PoolCar| !c.tags.is_empty() || c.pace.iter().any(Option::is_some);
        for c in pool.cars.iter().filter(|c| c.race() == Some(true)).filter(car) {
            let why = enters(&c.id);
            if rally(c) {
                rallies += usize::from(why == Some(Ok(())) && want.admits(c));
                continue;
            }
            assert!(!want.admits(c), "{name}: {} {} as an opponent", c.id, c.name);
            assert!(
                why.as_ref().is_none_or(|w| *w == Err("Only for road and rally cars.".into())),
                "{name}: {} {}: {why:?}",
                c.id,
                c.name
            );
            circuit += usize::from(why.is_some());
        }
        println!("{name}: {circuit} circuit race cars refused, {rallies} rally cars get in");
        assert!(circuit > 150 && rallies > 20, "{name}: {circuit} {rallies}");
        assert_eq!(enters("gt4-mits0027"), Some(Ok(())), "{name}: a road car");
    }
}

/// Whatever is installed beside GT2, every event of the leagues that is listed has a race, a car that may enter it and
/// a full field of opponents, or says that no car for it is installed.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn every_listed_event_can_be_entered_on_every_install() {
    use crate::events::book::Book;
    use crate::mixed::{data, entry::Maker, title as fields};
    let (gt2, data) = crate::mixed::classic_of(&roots()).unwrap();
    for n in 0..8u8 {
        let there = |r: &std::path::PathBuf| {
            let others = ["gt1", "gt3", "gt4"];
            others.iter().position(|g| r.ends_with(g)).is_none_or(|i| n & (1 << i) != 0)
        };
        let on: Vec<_> = roots().into_iter().filter(there).collect();
        let (book, pool) = (Book::with(&on, &Programs::default()), data::Pool::read(&on));
        let m = &mut Maker::new(&on, &gt2, &data).unwrap();
        let mut listed = 0;
        for e in book.events.iter().filter(|e| crate::events::programs::is_own(&e.id)) {
            // (an event for cars with a tag none of which is installed stays listed and says so:
            // `the_master_league_on_few_games`)
            if career::param(&e.params, programs::NO_CARS).is_some() {
                assert_eq!(
                    crate::events::title::not_yet(e).as_deref(),
                    Some("No car for this event is installed."),
                    "{}",
                    e.id
                );
                continue;
            }
            assert!(!e.races.is_empty() && crate::events::title::not_yet(e).is_none(), "{} with {on:?}", e.id);
            let count = usize::from(crate::events::title::cars(&e.races[0])) - 1;
            let d = fields::draw_on(m, &on, &pool, e, count, 1, data::Profile::Modern, true);
            let d = d.unwrap_or_else(|x| panic!("{} with {on:?}: {x}", e.id));
            assert_eq!(d.field.len(), count, "{} with {on:?}", e.id);
            listed += 1;
        }
        println!("{listed} events with {on:?}");
        assert!(listed == 97 || (listed == 94 && n & 0b110 == 0), "{listed} with {on:?}");
    }
}

/// The World Rallies are for rally cars: every other installed car that can be owned is refused for the player, with
/// the reason, and is no rival; a rally car gets in, and the player's own rally car is not the rival.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_world_rallies_take_rally_cars_only() {
    use crate::events::book::{Book, Facts};
    use crate::garage::shop::Shop;
    use menu::events::Hall;
    let (book, pool) = (Book::with(&roots(), &Programs::default()), crate::mixed::data::Pool::read(&roots()));
    let shop = Shop::open(&roots()).unwrap();
    let all = roots();
    let (o, classic) = crate::mixed::classic_of(&all).unwrap();
    let maker = &mut crate::mixed::entry::Maker::new(&all, &o, &classic).unwrap();
    let rally = |c: &crate::mixed::data::PoolCar| c.tags.iter().any(|t| t == "rally");
    for name in ["dirt", "tarmac", "snow"] {
        let full = book.event(&format!("gtl-event-master-{name}")).expect("the rally").clone();
        assert_eq!((full.races.len(), crate::events::title::cars(&full.races[0])), (4, 2), "{name}");
        let want = crate::mixed::pick::Wants::of_title(&full, &pool).unwrap();
        let mut e = full.clone();
        e.rules.retain(|p| p.name != "tires");
        let enters = |id: &str| {
            let g = crate::garage::Garage::test(&[id]);
            let f = Facts::of(&shop, &g.cars[0], None).ok()?;
            Some(book.may_enter_in(Hall::Master, &e, &g, Some(&f), menu::garage::Units::Us))
        };
        let (mut out, mut circuit) = (0, 0);
        for (k, c) in pool.cars.iter().filter(|c| !rally(c)).enumerate() {
            assert!(!want.admits(c), "{name}: {} {} as a rival", c.id, c.name);
            // (every race car, and a road car in ten)
            if c.race() == Some(false) && k % 10 != 0 {
                continue;
            }
            let Some(why) = enters(&c.id) else { continue };
            assert_eq!(why, Err("Only for rally cars.".into()), "{name}: {} {}", c.id, c.name);
            out += 1;
            circuit += usize::from(c.race() == Some(true));
        }
        assert_eq!(enters("gt4-fdeu0004"), Some(Ok(())), "{name}");
        // with the tires rule kept: a road car without dirt tires is not sent to buy them, a rally car is
        let asked = |id: &str| {
            let g = crate::garage::Garage::test(&[id]);
            let f = Facts::of(&shop, &g.cars[0], None).unwrap();
            book.may_enter_in(Hall::Master, &full, &g, Some(&f), menu::garage::Units::Us)
        };
        assert_eq!(asked("gt4-mits0027"), Err("Only for rally cars.".into()), "{name}");
        let tires = if name == "tarmac" { Ok(()) } else { Err("Your car needs dirt tires (GT Auto, Tires).".into()) };
        assert_eq!(asked("gt4-fdeu0004"), tires, "{name}");
        assert!(circuit > 100, "{name}: {circuit} circuit race cars");
        // the rival is never the player's own car
        for seed in 0..20 {
            let modern = crate::mixed::data::Profile::Modern;
            let own = Some("gt2-m2w5r");
            let d =
                crate::mixed::title::draw_on_for(maker, &roots(), &pool, &full, 1, seed, modern, true, own).unwrap();
            let crate::mixed::Rival::Car { id, .. } = &d.field[0] else { panic!("{:?}", d.field) };
            assert!(id != "gt2-m2w5r" && rally(pool.cars.iter().find(|c| c.id == *id).unwrap()), "{name}: {id}");
        }
        println!("{name}: {out} cars that are no rally cars refused, {circuit} of them circuit race cars");
    }
}
