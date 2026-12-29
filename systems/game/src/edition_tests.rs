//! Editions on installed roots that hold one (`GTL_INSTALLED`): the lists that are
//! drawn from do not see them, and every one of their cars races from its own rows.

use std::collections::BTreeSet;

use engine_core::units::{disc_ps_w, whole_hp};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::catalog::{CATALOG_ID, Catalog, edition_tag};
use ovol::models::records::origin::Origin;
use physics::PhysicsModel;
use profile_classic::load::{ClassicData, RaceOptions};

use crate::tests::support::roots;
use crate::race::{CarCx, DriveRequest, build_car};

/// The editions with cars.
fn car_editions(roots: &[std::path::PathBuf]) -> Vec<String> {
    let [cars, _] = crate::arcade::installed_editions(roots);
    cars
}

fn record<T: ovol::models::records::Record>(o: &Ovol, id: &str, kind: Kind) -> T {
    let key = Key { id: id.into(), kind: kind.tag(), sub: 0 };
    o.read_record(&key).unwrap_or_else(|| panic!("{id}: no {kind:?}")).unwrap()
}

fn catalog_of(o: &Ovol) -> Catalog {
    let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
    o.read_each(&key).into_iter().next().expect("a catalog").1.unwrap()
}

/// Whether `id` is an edition's car with a row of its own.
fn with_rows(o: &Ovol, data: &ClassicData, id: &str) -> bool {
    let Some(tag) = edition_tag(id).filter(|_| id.starts_with("gt2-")) else { return false };
    let code = id.trim_start_matches("gt2-").split('~').next().and_then(cardb::ids::CarId::from_code);
    let own = data.edition(o, tag).unwrap();
    code.is_some_and(|c| own.cars.cars.iter().any(|r| r.id == c.0))
}

/// The lists the opponents, the dealers and the prizes come from have no edition's car; Arcade's has, and only where
/// the session names the edition.
#[test]
#[ignore = "needs an installed edition (GTL_INSTALLED)"]
fn only_the_lists_a_person_picks_from_show_them() {
    let opened: Vec<_> = roots().into_iter().map(|r| (Ovol::shared(&r).unwrap(), r)).collect();
    let croots: Vec<_> = opened.iter().map(|(o, p)| catalog::Root { path: p, ovol: o }).collect();
    let plain = catalog::cars::Installed::read(&croots).cars;
    assert!(plain.iter().all(|c| edition_tag(&c.id).is_none()));
    let all = catalog::cars::Installed::read_with_editions(&croots).cars;
    assert!(all.len() > plain.len(), "no edition installed");
    let tags = car_editions(&roots());
    assert!(!tags.is_empty());
    let lists = crate::arcade::Lists::read(&roots());
    let (own, editions): (Vec<_>, Vec<_>) = lists.cars.iter().partition(|c| c.edition.is_none());
    assert!(own.iter().all(|c| edition_tag(&c.id).is_none()) && !editions.is_empty());
    assert!(editions.iter().all(|c| c.edition.as_ref().is_some_and(|(t, l)| tags.contains(t) && !l.is_empty())));
    // a session that names no edition (a recording from before them) lists the game's own cars
    let count = |named: Vec<String>| {
        let layout = menu::Layout::from_json(crate::tests::support::LAYOUT);
        let session = crate::Session { roots: roots(), skip_title: true, editions: named, ..Default::default() };
        let o = crate::script::Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
        let mut r = crate::script::Run::new(crate::Game::new(session, layout.unwrap()), None, &o, |_| {});
        r.script("connect 0\nwait 1\nmove 160 275\nclick\nwait 4\n").unwrap();
        r.game.arcade.as_ref().expect("Arcade Mode").cars.len()
    };
    assert_eq!(count(Vec::new()), own.len());
    assert_eq!(count(tags), own.len() + editions.len());
}

/// Every car of every edition is built for a race from its own disc's rows with figures a car can have; and a car
/// the installer found to be the game's own gives, from the edition's rows, the very entry the game's rows give.
#[test]
#[ignore = "needs an installed edition (GTL_INSTALLED)"]
fn every_car_races_from_its_own_rows() {
    let roots = roots();
    let root = &roots[0];
    let o = Ovol::shared(root).unwrap();
    let data = ClassicData::read(&o).unwrap();
    let cx = CarCx { roots: &roots, root, o: &o, data: &data, stem: "laguna", options: RaceOptions::default(), gearbox: None };
    let mut seen = BTreeSet::new();
    let mut bad = Vec::new();
    let cat = catalog_of(&o);
    let cars: Vec<&str> = cat.cars.iter().map(|l| l.id.as_str()).filter(|id| with_rows(&o, &data, id)).collect();
    for c in cars {
        let req = DriveRequest { car: Some(c.to_string()), ..Default::default() };
        let built = match build_car(&cx, &req, &data.demos[0], true, 0, &mut Vec::new()) {
            Ok(b) => b,
            Err(e) => {
                bad.push(e);
                continue;
            }
        };
        let spec = &built.b.entries[0].spec;
        let p = cardb::engine::shown_power(spec);
        let (kg, ps) = (spec.body.weight.0, p.power_ps);
        if !(300..=4000).contains(&kg) || !(5..=2000).contains(&ps) {
            bad.push(format!("{}: {kg} kg, {} hp", c, whole_hp(p.power_kw() * 1000.0)));
        }
        // the race's power is the catalog's, the car's own
        let line = cat.cars.iter().find(|l| l.id == c).unwrap();
        if line.mass_kg.is_some_and(|m| (m - f64::from(kg)).abs() > 60.0) {
            bad.push(format!("{}: raced at {kg} kg, catalog {:?}", c, line.mass_kg));
        }
        if crate::arcade::power_curve(&[(root.clone(), o.clone())], Some(&data), c).is_none() {
            bad.push(format!("{}: no power curve", c));
        }
        seen.insert(c.to_string());
    }
    println!("{} cars raced, {} bad", seen.len(), bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
    // the same cars
    let mut same = 0;
    for tag in car_editions(&roots) {
        if !cat.cars.iter().any(|l| edition_tag(&l.id) == Some(&tag)) {
            continue; // (another title's)
        }
        let disc = cat.cars.iter().find(|l| edition_tag(&l.id) == Some(&tag)).unwrap();
        let disc = record::<Origin>(&o, &disc.id, Kind::Origin).found_on[0].disc.clone();
        let theirs = data.edition(&o, &tag).unwrap();
        for l in cat.cars.iter().filter(|l| edition_tag(&l.id).is_none()) {
            let found = record::<Origin>(&o, &l.id, Kind::Origin).found_on;
            let code = |s: &str| cardb::ids::CarId::from_code(s).map(|c| c.0);
            let Some(other) = found.iter().skip(1).find(|f| f.disc == disc).and_then(|f| code(&f.code)) else {
                continue;
            };
            let Some(mine) = code(&found[0].code).filter(|m| data.cars.cars.iter().any(|c| c.id == *m)) else {
                continue;
            };
            let spec = |d: &ClassicData, c: u32| {
                use cardb::build;
                let tune = build::stock_setup(&d.cars, build::car_row(&d.cars, c).unwrap()).unwrap();
                build::race_spec(&d.cars, &tune).unwrap().0
            };
            assert_eq!(spec(&data, mine), spec(&theirs, other), "{}", l.id);
            same += 1;
        }
    }
    println!("{same} cars the same on both");
    assert!(same > 0);
}

/// Whether `id` is an edition's copy of a car the presenter refuses (GT2's physics need four wheels).
fn three_wheels(id: &str) -> bool {
    catalog::sale::THREE_WHEELERS.iter().any(|c| id.split('~').next() == Some(c))
}

/// Every car of every GT4 edition is presented for a race from its record: a weight and a power a car can have (the
/// 1886 Daimler's 1.1 hp is shown as 0), the
/// catalog's weight, an engine sound that is installed and a power curve to show.
#[test]
#[ignore = "needs GT2 and a GT4 edition (GTL_INSTALLED)"]
fn every_gt4_car_races() {
    let roots = roots();
    let opened: Vec<_> = roots.iter().map(|r| (r.clone(), Ovol::shared(r).unwrap())).collect();
    let data = ClassicData::read(&opened[0].1).unwrap();
    let (_, o) = opened.iter().find(|(p, _)| p.join("gt4").is_dir()).expect("GT4");
    let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
    let cats = o.read_each::<Catalog>(&key).into_iter().filter_map(|(_, c)| c.ok());
    let lines: Vec<_> = cats.flat_map(|c| c.cars).filter(|l| l.id.starts_with("gt4-")).collect();
    let cx = CarCx { roots: &roots, root: &roots[0], o: &opened[0].1, data: &data, stem: "laguna", options: RaceOptions::default(), gearbox: None };
    let (mut n, mut bad) = (0, Vec::new());
    for l in lines.iter().filter(|l| edition_tag(&l.id).is_some() && !three_wheels(&l.id)) {
        n += 1;
        let req = DriveRequest { car: Some(l.id.clone()), ..Default::default() };
        let built = match build_car(&cx, &req, &data.demos[0], true, 0, &mut Vec::new()) {
            Ok(b) => b,
            Err(e) => {
                bad.push(e);
                continue;
            }
        };
        let spec = &built.b.entries[0].spec;
        let (kg, ps) = (spec.body.weight.0, cardb::engine::shown_power(spec).power_ps);
        if !(200..=6000).contains(&kg) || !(0..=2000).contains(&ps) {
            bad.push(format!("{}: {kg} kg, {} hp", l.id, whole_hp(disc_ps_w(f64::from(ps)))));
        }
        if l.mass_kg.is_some_and(|m| (m - f64::from(kg)).abs() > 60.0) {
            bad.push(format!("{}: raced at {kg} kg, catalog {:?}", l.id, l.mass_kg));
        }
        if crate::arcade::power_curve(&opened, Some(&data), &l.id).is_none() {
            bad.push(format!("{}: no power curve", l.id));
        }
        let car: ovol::models::records::car::Car = record(o, &l.id, Kind::Car);
        match &car.engine_sound {
            Some(s) => drop(record::<ovol::models::records::engine_sound::EngineSound>(o, &s.part, Kind::EngineSound)),
            None => bad.push(format!("{}: no engine sound", l.id)),
        }
    }
    if n == 0 {
        println!("no GT4 edition installed: nothing to race");
    }
    println!("{n} GT4 edition cars raced, {} bad", bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Six of Spec II's new cars on two courses, on Classic and on Professional.
#[test]
#[ignore = "needs the Spec II edition (GTL_INSTALLED)"]
fn six_spec_ii_cars_race() {
    if !car_editions(&roots()).iter().any(|t| t == "specii") {
        println!("Spec II is not installed: nothing to race");
        return;
    }
    let six = ["peug0013", "lxus0011", "vxhl0001", "hydi0009", "mazd0093", "toyt0018"];
    let six: Vec<String> = six.iter().map(|c| format!("gt4-{c}~specii")).collect();
    for course in ["gt2-laguna", "gt2-seattle"] {
        for level in [physics::Level::Classic, physics::Level::Professional] {
            let cars = raced(course, level, &six, 60).unwrap();
            println!("{course} {level:?}: {cars:.0?}");
            assert!(cars.iter().all(|c| c.1 > 60.0 && c.2 > 500.0), "{cars:?}");
        }
    }
}

/// The game's own records are as they were: the same catalog lines, and in an installed car only more discs it was
/// found on (`GTL_PLAIN`: the same GT2 install without editions).
#[test]
#[ignore = "needs an installed edition (GTL_INSTALLED) and the same install without it (GTL_PLAIN)"]
fn the_games_own_records_stay() {
    let plain = std::env::var_os("GTL_PLAIN").expect("GTL_PLAIN");
    let (a, b) = (Ovol::shared(std::path::Path::new(&plain)).unwrap(), Ovol::shared(&roots()[0]).unwrap());
    let (old, new) = (catalog_of(&a), catalog_of(&b));
    let stock: Vec<_> = new.courses.iter().filter(|l| edition_tag(&l.id).is_none()).cloned().collect();
    assert_eq!(old.courses, stock);
    let own: Vec<_> = new.cars.iter().filter(|l| edition_tag(&l.id).is_none()).cloned().collect();
    assert_eq!(old.cars, own);
    for l in &old.cars {
        let (x, y): (Origin, Origin) = (record(&a, &l.id, Kind::Origin), record(&b, &l.id, Kind::Origin));
        assert_eq!((&x.made_by, &x.inputs, &x.parts), (&y.made_by, &y.inputs, &y.parts), "{}", l.id);
        assert!(y.found_on.starts_with(&x.found_on), "{}", l.id);
    }
    for l in new.cars.iter().filter(|l| edition_tag(&l.id).is_some()) {
        let stock = l.id.split('~').next().unwrap();
        let has = old.cars.iter().any(|o| o.id == stock);
        assert_eq!(l.source.edition_of.as_deref(), has.then_some(stock), "{}", l.id);
        assert!(l.description.label.is_some(), "{}", l.id);
    }
}

/// `six` raced on a course for `seconds`, all driven by the AI: each car's highest speed (km/h) and the meters it
/// drove. A position or a speed that is no number, and one no car reaches, is an error.
fn raced(course: &str, level: physics::Level, six: &[String], seconds: u32) -> Result<Vec<(String, f64, f64)>, String> {
    let layout = menu::Layout::from_json(crate::tests::support::LAYOUT);
    let controls = crate::pad::Controls { physics: profiles::choice(level), ..Default::default() };
    let session = crate::Session {
        roots: roots(),
        skip_title: true,
        editions: car_editions(&roots()),
        controls,
        ..Default::default()
    };
    let o = crate::script::Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
    let mut r = crate::script::Run::new(crate::Game::new(session, layout.unwrap()), None, &o, |_| {});
    let field: Vec<String> = six[1..].iter().map(|c| format!("{c}:0")).collect();
    r.script(&format!("drive {course} car {} single 9 easy 5 field {}\nwait 1\nautopilot on\n", six[0], field.join(",")))?;
    let mut out: Vec<(String, f64, f64)> = six.iter().map(|c| (c.clone(), 0.0, 0.0)).collect();
    for _ in 0..seconds * 10 {
        r.line("wait 0.1")?;
        let race = r.game.race.as_ref().ok_or("no race")?;
        let cars = race.model.cars();
        if cars.len() != six.len() {
            return Err(format!("{} of {} cars", cars.len(), six.len()));
        }
        for (c, line) in cars.iter().zip(&mut out) {
            if !c.speed.is_finite() || !c.position.iter().all(|v| v.is_finite()) || c.speed.abs() * 3.6 > 500.0 {
                return Err(format!("{}: {:?} at {:?}", line.0, c.speed, c.position));
            }
            line.1 = line.1.max(c.speed * 3.6);
            line.2 += c.speed.abs() * 0.1;
        }
    }
    Ok(out)
}

/// Two laps of `course` by six cars, all driven by the AI: when each came past the line the second time (None: not
/// within 15 minutes), and how far the lowest one was under the road's lowest point (meters; negative: never under it).
/// None when the course has no line to race on (a time trial is built on it instead).
fn lapped(roots: &[std::path::PathBuf], course: &str, level: physics::Level) -> Option<([Option<f64>; 6], f64)> {
    let road: ovol::models::records::course::Physics = roots
        .iter()
        .map(|r| Ovol::shared(r).unwrap())
        .find_map(|o| o.read_record(&Key { id: course.into(), kind: Kind::Physics.tag(), sub: 0 }))
        .expect("the course's physics")
        .unwrap();
    let floor = road.road_points.iter().map(|p| f64::from(p[1]) * road.unit_m).fold(f64::MAX, f64::min);
    // (GT4's courses are raced at 1.2 times their size, so the lowest road may be that much lower)
    let floor = floor.min(1.2 * floor);
    let controls = crate::pad::Controls { physics: profiles::choice(level), ..Default::default() };
    let [editions, course_editions] = crate::arcade::installed_editions(roots);
    let layout = menu::Layout::from_json(crate::tests::support::LAYOUT);
    let session = crate::Session {
        roots: roots.to_vec(),
        skip_title: true,
        editions,
        course_editions,
        controls,
        ..Default::default()
    };
    let o = crate::script::Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
    let mut r = crate::script::Run::new(crate::Game::new(session, layout.unwrap()), None, &o, |_| {});
    let drive = |mode: &str| format!("drive {course} car gt2-n2gpr {mode}\nwait 1\nautopilot on\n");
    if r.script(&drive("single 9 easy 5")).is_err() {
        r.script(&format!("drive {course} car gt2-n2gpr\nwait 2\n")).unwrap();
        assert!(r.game.race.is_some(), "{course}: no free drive either");
        return None;
    }
    let (mut at, mut low) = ([None; 6], f64::MIN);
    for step in 0..9000 {
        r.line("wait 0.1").unwrap();
        let cars = r.game.race.as_ref().expect("a race").model.cars();
        assert_eq!(cars.len(), 6, "{course}");
        for (c, t) in cars.iter().zip(&mut at) {
            assert!(c.position.iter().all(|v| v.is_finite()), "{course}: {:?}", c.position);
            low = low.max(floor - c.draw_position[1]);
            if c.lap >= 2 && t.is_none() {
                *t = Some(f64::from(step) / 10.0);
            }
        }
        if at.iter().all(Option::is_some) {
            break;
        }
    }
    Some((at, low))
}

/// Every course of every edition is raced by a full field on Classic and on Professional, beside the stock course it is
/// an edition of (`GTL_COURSE`: only those whose ID has it).
#[test]
#[ignore = "needs an edition with courses (GTL_INSTALLED); long"]
fn every_course_is_raced() {
    let (roots, only) = (roots(), std::env::var("GTL_COURSE").unwrap_or_default());
    let mut bad = Vec::new();
    let arcade = crate::arcade::Arcade::of(crate::arcade::Lists::read(&roots));
    let listed: BTreeSet<String> = arcade.courses.into_iter().map(|c| c.id).collect();
    for root in &roots {
        for l in catalog_of(&Ovol::shared(root).unwrap()).courses {
            if edition_tag(&l.id).is_none() || !l.id.contains(&only) {
                continue;
            }
            for level in [physics::Level::Classic, physics::Level::Professional] {
                let run = lapped(&roots, &l.id, level);
                let stock = l.source.edition_of.as_ref().map(|s| lapped(&roots, s, level));
                println!("{}\t{}\t{run:.1?}\tstock {stock:.1?}", l.id, level.name());
                let all = |r: &Option<([Option<f64>; 6], f64)>| r.is_none_or(|(t, low)| t.iter().all(Option::is_some) && low < 1.0);
                // (a license or test course may have no way round: its stock one says so, or the list that leaves it out)
                if !all(&run) && listed.contains(&l.id) && stock.as_ref().is_none_or(all) {
                    bad.push(format!("{} {}", l.id, level.name()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Six new cars on two courses, on Classic and on Professional.
#[test]
#[ignore = "needs the A-Spec edition (GTL_INSTALLED)"]
fn six_cars_race() {
    let six = ["gt2-if40n", "gt2-gbnzn", "gt2-um01r", "gt2-t2tar", "gt2-n2gpr", "gt2-fp2xr"];
    let six: Vec<String> = six.iter().map(|c| format!("{c}~aspec")).collect();
    for course in ["gt2-laguna", "gt2-seattle"] {
        for level in [physics::Level::Classic, physics::Level::Professional] {
            let cars = raced(course, level, &six, 150).unwrap();
            for (id, top, m) in &cars {
                println!("{course} {}: {id} {top:.0} km/h, {m:.0} m", level.name());
                assert!((120.0..400.0).contains(top) && *m > 2500.0, "{id}: {top} km/h, {m} m");
            }
        }
    }
}

/// Every car of every edition drives: a minute in sixes on Classic, and a slow one again among its own kind (it may
/// have stood behind another). `GTL_CARS`: only those with one of these words (with commas) in their ID.
#[test]
#[ignore = "needs an installed edition (GTL_INSTALLED); long"]
fn every_car_drives() {
    let lists = crate::arcade::Lists::read(&roots());
    let words = std::env::var("GTL_CARS").unwrap_or_default();
    let asked = |id: &str| words.split(',').any(|w| id.contains(w));
    let ids = lists.cars.iter().filter(|c| c.edition.is_some() && asked(&c.id) && !three_wheels(&c.id));
    let ids: Vec<String> = ids.map(|c| c.id.clone()).collect();
    let race = |six: &[String]| raced("gt2-laguna", physics::Level::Classic, six, 60).unwrap();
    let slow = |top: f64, m: f64| top < 75.0 || m < 650.0;
    let best = |a: (f64, f64), b: (f64, f64)| if b.1 > a.1 { b } else { a };
    let mut bad = Vec::new();
    for at in (0..ids.len()).step_by(6) {
        let six: Vec<String> = (at..at + 6).map(|i| ids[i % ids.len()].clone()).collect();
        for (id, top, m) in race(&six) {
            println!("{id}\t{top:.0} km/h\t{m:.0} m");
            if !slow(top, m) {
                continue;
            }
            let alone = |id: &str| race(&vec![id.to_string(); 6]).into_iter().map(|c| (c.1, c.2)).fold((0.0, 0.0), best);
            let own = alone(&id);
            // a car that is slow in the game it comes from may be as slow here (a 2CV, a car from 1886)
            let stock = id.split('~').next().filter(|s| lists.cars.iter().any(|c| c.id == *s)).map(alone);
            let as_stock = stock.is_some_and(|s| own.0 >= 0.8 * s.0 && own.1 >= 0.8 * s.1);
            println!("{id}\talone {own:.0?}, stock {stock:.0?}");
            if slow(own.0, own.1) && !as_stock {
                bad.push(format!("{id}: {top:.0} km/h, {m:.0} m"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// An edition's car that looks, sounds and drives as the game's own is installed but not listed; every other one is.
#[test]
#[ignore = "needs an installed edition (GTL_INSTALLED)"]
fn a_car_that_is_no_different_is_not_listed() {
    let roots = roots();
    let o = Ovol::shared(&roots[0]).unwrap();
    let data = ClassicData::read(&o).unwrap();
    let own: Vec<(String, ClassicData)> = car_editions(&roots)
        .into_iter()
        .filter_map(|t| Some((t.clone(), data.edition(&o, &t).ok()?))) // (None: another title's)
        .collect();
    let listed: BTreeSet<String> = crate::arcade::Lists::read(&roots).cars.into_iter().map(|c| c.id).collect();
    let mut hidden = 0;
    for l in catalog_of(&o).cars.iter().filter(|l| with_rows(&o, &data, &l.id)) {
        let (_, d) = own.iter().find(|(t, _)| edition_tag(&l.id) == Some(t)).unwrap();
        let same = crate::arcade::same_car(&o, &data, d, &l.id);
        assert_eq!(listed.contains(&l.id), !same, "{}", l.id);
        if same {
            let stock = l.source.edition_of.as_deref().unwrap();
            assert!(listed.contains(stock), "{stock}");
            println!("not listed: {}", l.id);
            hidden += 1;
        }
    }
    println!("{hidden} not listed, {} listed", listed.iter().filter(|c| edition_tag(c).is_some()).count());
}

/// What an install gives the computer and the career: the opponents' pool, the events with their rules and prizes, the
/// fields drawn for every event on seeds and both physics, the Arcade's fields, the dealers, the used cars' lots, the
/// prizes of a win in every event and which cars may enter. One text each, by a name.
fn given(roots: &[std::path::PathBuf], players: &[&str]) -> Vec<(String, String)> {
    use crate::events::{book::Book, book::Facts, programs::Programs, settle, title};
    use crate::mixed::{self, data};
    use career::payout::Finish;
    let mut out = Vec::new();
    let (o, classic) = mixed::classic_of(roots).unwrap();
    let pool = data::Pool::read(roots);
    let root = roots[0].display().to_string();
    for c in &pool.cars {
        out.push((format!("pool {}", c.id), format!("{c:?}").replace(&root, "GT2")));
    }
    let makers: std::collections::BTreeMap<_, _> = pool.makers.iter().collect();
    out.push(("pool makers".into(), format!("{makers:?}")));
    let book = Book::with(roots, &Programs::default());
    out.push(("licenses".into(), format!("{:?}", book.licenses)));
    out.push(("awards".into(), format!("{:?}", book.awards)));
    let mut maker = mixed::entry::Maker::new(roots, &o, &classic).unwrap();
    let shop = crate::garage::shop::Shop::open(roots).unwrap().engine_vendors(true);
    let mut garage = crate::garage::Garage::test(&["gt2-nr33n", "gt3-am0006", "gt4-cizt0001", "gt2-h2cnr", "gt1-car-058"]);
    garage.events.seed = 7;
    let ask: Vec<_> = garage.cars.iter().map(|c| (c.id.clone(), None, false, 0)).collect();
    let rows = menu::garage::rows_of(roots, &ask);
    let facts: Vec<Facts> = garage
        .cars
        .iter()
        .map(|c| Facts::of(&shop, c, rows.iter().find(|r| r.id == c.id)).unwrap())
        .collect();
    let offers = shop.can_win(&garage.cars[0]).unwrap();
    for e in &book.events {
        out.push((format!("event {}", e.id), format!("{e:?}")));
        let Some(code) = Book::code(e).filter(|_| e.kind != ovol::models::records::event::EventKind::Rally) else {
            continue;
        };
        for (seed, p) in [(1, 0), (2, 1), (77, 0), (4_000_000_000, 1)] {
            let p = data::Profile::ALL[p];
            let named = title::is_title(&e.id) || crate::events::programs::is_own(&e.id);
            let f = if named {
                let count = e.races.first().map_or(5, |r| usize::from(title::cars(r)) - 1);
                let mixed = seed != 2;
                mixed::title::draw_on(&mut maker, roots, &pool, e, count, seed, p, mixed)
            } else {
                let native = code.round(u8::from(e.races.len() > 1));
                mixed::draw(&mut maker, &classic, &pool, e, &native, seed, p)
            };
            out.push((format!("field {} {seed} {p:?}", e.id), f.map_or_else(|e| e, |d| mixed::words(&d.field))));
        }
        if let Some(h) = Book::hall_of(e) {
            let may = |f: &Facts| book.may_enter_in(h, e, &garage, Some(f), crate::garage::units(hud::Units::Mph));
            let may: Vec<_> = facts.iter().map(may).collect();
            out.push((format!("may enter {}", e.id), format!("{may:?}")));
            let f = if e.races.len() > 1 { Finish::Series { standing: 1 } } else { Finish::Race { place: 1 } };
            let won = settle::ToWin { offers: &offers, today: shop.today() };
            for n in 0..2 {
                let got = settle::settle(&book, &mut garage, e, f, &|id, k| book.paint(id, k), Some(won));
                out.push((format!("win {n} {}", e.id), format!("{got:?}")));
            }
        }
    }
    for player in players {
        for seed in 1..=20u32 {
            let picks: Vec<u16> = (0..5).map(|k| (seed * 31 + k * 17) as u16 % 200 + 1).collect();
            for p in data::Profile::ALL {
                let d = mixed::draw_arcade(&mut maker, &pool, Some(player), "gt2-highway", &picks, seed, p).unwrap();
                out.push((format!("arcade {player} {seed} {p:?}"), mixed::words(&d.field)));
            }
        }
    }
    let mut d = menu::dealers::Dealers::new(roots.to_vec());
    d.load();
    out.push(("dealers".into(), format!("{:?}", d.lineup().unwrap())));
    for day in (1..=1500).step_by(5) {
        let mut d = d.clone();
        d.open_used(day);
        out.push((format!("used cars day {day}"), format!("{:?}", d.lineup().unwrap())));
    }
    out
}

/// The same opponents, dealers, used cars, prizes and entry rules with and without an edition, and no edition's car in
/// any of them (`GTL_PLAIN`: the same GT2 install without).
#[test]
#[ignore = "needs an installed edition (GTL_INSTALLED) and the same install without it (GTL_PLAIN)"]
fn the_computer_and_the_career_never_meet_them() {
    let with = roots();
    let mut without = with.clone();
    without[0] = std::env::var_os("GTL_PLAIN").expect("GTL_PLAIN").into();
    let players = ["gt2-nr33n", "gt2-c427n", "gt4-cizt0001"];
    let (a, b) = (given(&without, &players), given(&with, &players));
    assert_eq!(a.len(), b.len());
    let mut kinds = std::collections::BTreeMap::<&str, usize>::new();
    for ((name, x), (other, y)) in a.iter().zip(&b) {
        assert_eq!(name, other);
        assert!(x == y, "{name} differs");
        assert!(!y.contains("~"), "{name} names an edition's car");
        *kinds.entry(name.split(' ').next().unwrap()).or_default() += 1;
    }
    let drawn = b.iter().filter(|(n, f)| n.starts_with("field ") && f.contains('-') && !f.contains(' ') && f != "-").count();
    assert!(drawn > 1000, "{drawn}");
    println!("the same with and without: {kinds:?}, {drawn} fields with cars of the pool");
}

/// An Arcade Single Race in an edition's car: the player drives it, from its own rows, against the game's cars.
#[test]
#[ignore = "needs the A-Spec edition (GTL_INSTALLED)"]
fn a_player_races_one_against_the_games_cars() {
    for (physics, mixed) in [("classic", "on"), ("classic", "off"), ("modern", "on")] {
        for car in ["gt2-if40n~aspec", "gt2-n2gpr~aspec"] {
            let mut r = crate::mixed::live::game(physics, mixed);
            r.game.session.editions = car_editions(&roots());
            r.script(&format!(
                "connect 0\nwait 1\nmove 160 275\nclick\nwait 4\narcade course gt2-laguna\narcade car {car}\n\
                 arcade mode single\narcade laps 2\narcade start\nwait 1\narcade go\nwait 1\npadstate a 20\n"
            ))
            .unwrap();
            let s = r.game.race.as_ref().expect("a race");
            let ids: Vec<&str> = s.field.iter().filter_map(|e| e.id.as_deref()).collect();
            assert_eq!((s.field.len(), s.request.car.as_deref()), (6, Some(car)), "{ids:?}");
            assert!(ids.iter().skip(1).all(|c| edition_tag(c).is_none()), "{ids:?}");
            assert!(s.driven_m > 50.0, "{car}: {} m", s.driven_m);
            println!("{physics} {mixed}: {car} against {:?}, {:.0} m", &ids[1..], s.driven_m);
        }
    }
}
