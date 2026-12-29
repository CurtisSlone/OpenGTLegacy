//! The engine's vendors on the installed content: GT Auto's stock and page with them, the cars
//! that have GT2's own turbos and NA tunes, and what the cheap tiers' parts give.

use std::path::PathBuf;

use engine_core::units::whole_hp;
use career::parts::{self, Grade, Make, vendor};
use game::garage::gtauto::{Desk, model};
use game::garage::parts::Origin;
use game::garage::shop::{Buy, Refusal, Shop};
use game::garage::{Garage, file};
use menu::garage::Units;
use menu::gtauto::{Model, PartRow, State, Which};
use cardb::part_scales::peak_power;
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
    Shop::open(&roots()).unwrap().maker_stages(true).engine_vendors(true)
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

/// Every vendor's parts of this period on sale are complete, the cheap seven are always there, GT2's own turbos and NA
/// tunes are not, and the other families' stock is the one there always was.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_vendor_shown_is_whole() {
    let (shop, before) = (shop(), Shop::open(&roots()).unwrap().maker_stages(true));
    for seed in 1..30 {
        let mut g = garage(&["gt2-nr33n"], seed);
        g.progress.day = seed as u32 * 10;
        let m = page(&shop, &g);
        let (na, turbo) = (shop.offers("gt2-nr33n").unwrap(), kind_of("turbo").unwrap());
        let stages = na.iter().filter(|o| o.item.kind() == turbo).count();
        assert!(stages >= 3);
        for kind in ["turbo", "na_tune", "muffler", "computer"] {
            let offered = shop.offers("gt2-nr33n").unwrap().iter().filter(|o| o.item.kind().id == kind).count();
            if offered == 0 {
                continue;
            }
            let of = |name: &str| rows(&m, kind).into_iter().filter(|r| r.maker == name && r.grade != menu::gtauto::Grade::Kit).count();
            let here: Vec<_> = vendor::vendors().filter(|b| of(b.name) > 0).collect();
            assert!(here.iter().all(|b| of(b.name) == offered), "{kind}");
            let cheap = here.iter().filter(|b| matches!(b.grade, Grade::Budget | Grade::Club)).count();
            assert_eq!(cheap, 7);
            assert!((2..=4).contains(&(here.len() - cheap)));
            let standard = rows(&m, kind).iter().filter(|r| r.grade == menu::gtauto::Grade::Standard).count();
            assert_eq!(standard, if matches!(kind, "turbo" | "na_tune") { 1 } else { 1 + offered }, "{kind}");
        }
        // (the new parts are the ones that come and go)
        assert!(m.fresh().all(|r| !matches!(r.grade, menu::gtauto::Grade::Budget | menu::gtauto::Grade::Club)));
        let rest = |s: &Shop| {
            let mut v = g.stock_for(s, 0).unwrap();
            v.retain(|s| s.make.kit.is_some() || parts::table::family(s.kind) != Some(parts::Family::Engine));
            v
        };
        assert_eq!(rest(&shop), rest(&before));
        let e = g.buy_part(&shop, 0, Item::of("turbo", 1).unwrap(), Buy::Fit, 1);
        assert!(matches!(e, Err(Refusal::NotOffered(_))), "{e:?}");
    }
}

/// Any vendor on sale can be climbed to its top on that day, and a second car finds the same parts again.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_vendor_can_be_completed() {
    let shop = shop();
    let mut n = 0;
    for seed in 1..12 {
        let mut g = garage(&["gt2-nr33n", "gt2-nr33n"], seed);
        for car in [0, 1] {
            for kind in ["turbo", "na_tune"] {
                for b in vendor::vendors() {
                    for stage in 1..=4 {
                        let s = g.stock_for(&shop, car).unwrap().into_iter().find(|s| s.kind == kind && s.stage == stage && s.make.brand == b.key && s.make.kit.is_none());
                        let Some(s) = s.filter(|_| Item::of(kind, stage).is_some_and(|i| shop.offers("gt2-nr33n").unwrap().iter().any(|o| o.item == i))) else { continue };
                        let serial = parts::serial(kind, stage, &s.make).unwrap();
                        g.buy_graded(&shop, car, &serial, Buy::Fit).unwrap_or_else(|e| panic!("{serial}: {e}"));
                        n += 1;
                    }
                }
            }
        }
        // a Tuned or Works vendor the player has stage 1 of sells the others in any period
        let mut h = garage(&["gt2-nr33n"], seed);
        let tuned = vendor::vendors().find(|b| b.key == "RH").unwrap();
        let s = career::parts::stock::of_vendor(0, "turbo", 1, tuned, 0, &|w| h.events.draw64(w)).unwrap();
        h.give_graded(&shop, 0, &parts::serial("turbo", 1, &s.make).unwrap(), (Origin::Prize, None), true).unwrap();
        for period in 0..40 {
            h.progress.day = period * 10;
            let all = h.stock_for(&shop, 0).unwrap();
            assert!((2..=3).all(|s| all.iter().any(|x| x.kind == "turbo" && x.stage == s && x.make.brand == "RH")));
        }
        assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
    }
    assert!(n > 400, "{n}");
}

/// A car that has GT2's own turbo and NA tune from before: they show, fit, come off and sell, and the stages it does not
/// have are not for sale. With the graded parts off they all are.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn an_old_car_keeps_its_standard_parts() {
    let shop = shop();
    let mut g = garage(&["gt2-nr33n"], 3);
    g.give_standard(&shop, 0, Item::of("turbo", 2).unwrap(), true).unwrap();
    let standard = |g: &Garage| -> Vec<(u8, State, bool)> {
        let m = page(&shop, g);
        let v = rows(&m, "turbo").into_iter().filter(|r| r.key.which == Which::Standard);
        v.map(|r| (r.key.stage, r.state.clone(), r.sell.is_some())).collect()
    };
    assert_eq!(standard(&g), [(0, State::Owned, false), (2, State::Fitted, false)]);
    let power = |g: &Garage| peak_power(&shop.work(&g.cars[0]).unwrap().spec(&shop, &g.cars[0]).unwrap()).unwrap();
    let with = power(&g);
    g.fit_stock(&shop, 0, kind_of("turbo").unwrap()).unwrap();
    assert!(power(&g) < with);
    assert_eq!(standard(&g), [(0, State::Fitted, false), (2, State::Owned, true)]);
    g.fit_part(&shop, 0, Item::of("turbo", 2).unwrap()).unwrap();
    assert_eq!(power(&g), with);
    assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
    g.fit_stock(&shop, 0, kind_of("turbo").unwrap()).unwrap();
    let id = g.cars[0].parts[0].id;
    assert!(g.sell_part(&shop, 0, id).unwrap() > 0);
    assert_eq!(standard(&g), [(0, State::Fitted, false)]);
    let before = Shop::open(&roots()).unwrap().maker_stages(true);
    g.buy_part(&before, 0, Item::of("turbo", 1).unwrap(), Buy::Fit, 1).unwrap();
}

/// Two and three parts of one vendor on the car say so, and give what they say.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn matching_parts_say_so() {
    let shop = shop();
    let mut g = garage(&["gt2-nr33n"], 3);
    let title = |g: &Garage| {
        let m = page(&shop, g);
        let k = m.kind("muffler").unwrap().1.on().unwrap().kit.clone().unwrap();
        (k.title, k.bonuses.iter().map(|b| b.1).collect::<Vec<_>>(), k.bonuses[0].0.clone())
    };
    let give = |g: &mut Garage, s: &str| g.give_graded(&shop, 0, &whole(s), (Origin::Prize, None), true).unwrap();
    give(&mut g, "DH-MF1-0-2-");
    assert_eq!(title(&g), ("Dunhollow on the car: 1".into(), vec![false, false], "2 parts: Low-rev torque +2.5%".into()));
    give(&mut g, "DH-CP0-0-2-");
    assert_eq!(title(&g).1, [true, false]);
    let low = |g: &Garage| g.cars[0].totals().get(parts::Effect::LowTorque);
    assert_eq!(low(&g), 166 * 2 + 250);
    give(&mut g, "DH-TB1-0-2-");
    assert_eq!((title(&g).1, low(&g)), (vec![true, true], 166 * 2 + 500 + 250 * 2));
}

/// What the vendors' parts give on the cars, against the original part and GT2's: the middle car gains from every Budget part
/// (a few cars lose, counted in the printout, with the cars where a Budget part gives more than a Club one),
/// and an NA tune or a turbo of theirs has 3 to 6% less power than GT2's.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_cheap_part_is_better_than_none() {
    let every: usize = std::env::var("VENDORS_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let shop = shop();
    // (one that asks for no lower stages)
    let free = Shop::open(&roots()[..1]).unwrap();
    let cars: Vec<String> = shop.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id)).step_by(every).collect();
    let mut seen = 0;
    for (kind, stages) in parts::table::kinds_in(parts::Family::Engine) {
        for stage in 1..=stages {
            let item = Item::of(kind, stage).unwrap();
            let key = parts::part_key(kind, stage).unwrap();
            // each car's best Budget power and worst Club power
            let mut ends = vec![(0.0f64, f64::MAX); cars.len()];
            for b in vendor::vendors().filter(|b| matches!(b.grade, Grade::Budget | Grade::Club)) {
                let (mut to_stock, mut to_gt2): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
                for (id, end) in cars.iter().zip(&mut ends) {
                    if !shop.offers(id).is_ok_and(|o| o.iter().any(|o| o.item == item)) {
                        continue;
                    }
                    let g = garage(&[id], 1);
                    let power = |g: &Garage| peak_power(&shop.work(&g.cars[0]).unwrap().spec(&shop, &g.cars[0]).unwrap()).unwrap();
                    let mut a = g.clone();
                    a.give_standard(&shop, 0, item, true).unwrap();
                    let mut c = g.clone();
                    // (with no bonus, as the plainest Budget part: a Club one has one, taken off here)
                    let bonus = parts::mods_of(kind, stage, b.grade)[0].key;
                    let bonus = if b.grade == Grade::Budget { "0".to_string() } else { format!("{bonus}00") };
                    let (k, s, make) = parts::decode(&whole(&format!("{}-{key}-{bonus}-2-", b.key)))
                    .unwrap();
                    let mods = make.mods.iter().filter(|m| m.key == vendor::HOUSE).cloned().collect();
                    let make = Make { mods, ..make };
                    c.parts_made += 1;
                    let part = game::garage::parts::Part { id: c.parts_made, kind: k.into(), stage: s, make: Some(make), origin: Origin::Prize, paid: None };
                    c.loose.push(part);
                    let id = c.parts_made;
                    c.move_part(&free, 0, id).unwrap();
                    c.fit_graded(&free, 0, id).unwrap();
                    let (was, gt2, now) = (power(&g), power(&a), power(&c));
                    to_stock.push((now / was - 1.0) * 100.0);
                    to_gt2.push((now / gt2 - 1.0) * 100.0);
                    match b.grade {
                        Grade::Budget => end.0 = end.0.max(now),
                        _ => end.1 = end.1.min(now),
                    }
                    seen += 1;
                }
                if to_stock.is_empty() {
                    continue;
                }
                to_stock.sort_by(f64::total_cmp);
                to_gt2.sort_by(f64::total_cmp);
                let of = |v: &[f64]| format!("{:+.1} {:+.1} {:+.1}", v[0], v[v.len() / 2], v[v.len() - 1]);
                let worse = to_stock.iter().filter(|v| **v <= 0.0).count();
                println!("{kind:15} {stage} {:12} {:3} cars, power against the original {:20}, against GT2's {}, {worse} no better than the original", b.name, to_stock.len(), of(&to_stock), of(&to_gt2));
                if b.grade == Grade::Budget {
                    let (ladder, mid) = (matches!(kind, "turbo" | "na_tune"), to_gt2[to_gt2.len() / 2]);
                    assert!(to_stock[to_stock.len() / 2] > 0.0, "{} {kind} {stage}", b.name);
                    assert!(!ladder || (-6.0..=-2.9).contains(&mid), "{} {kind} {stage}: {mid}", b.name);
                }
            }
            let over = cars.iter().zip(&ends).filter(|(_, e)| e.0 > e.1);
            let most = over.clone().map(|(_, e)| (e.0 / e.1 - 1.0) * 100.0).fold(0.0, f64::max);
            let names: Vec<&String> = over.clone().map(|(id, _)| id).take(5).collect();
            println!("{kind:15} {stage} best Budget over worst Club on {} cars, by {most:.1}% at most {names:?}", over.count());
        }
    }
    assert!(seen > 500, "{seen}");
}

/// GT2's AI driver alone on one course with the original part, GT2's stage and every vendor's on an NA and a turbo car, on
/// both physics models: the mean of the flying laps, beside the power and the price. Prints the table.
/// `VENDORS_CARS` (`KIND:CAR,...`), `VENDORS_STAGE`, `VENDORS_COURSE`, `VENDORS_LAPS`.
#[test]
#[ignore = "needs the installed OVol of the titles; some minutes"]
fn laps_by_vendor() {
    use profile_classic::input::PadCommand;
    use profile_classic::load::{self, ClassicData, RaceOptions};
    use profile_classic::resources::TireWear;
    use profile_classic::session::{FrameRecord, Runner};
    use modern_core::state::ModernPhysics;
    let var = |n: &str, or: &str| std::env::var(n).unwrap_or_else(|_| or.into());
    let (stage, laps): (u8, usize) = (var("VENDORS_STAGE", "3").parse().unwrap(), var("VENDORS_LAPS", "3").parse().unwrap());
    let course_name = var("VENDORS_COURSE", "laguna");
    let o = ovol::io::Ovol::shared(&roots()[0]).unwrap();
    let data = ClassicData::read(&o).map_err(|e| e.0).unwrap();
    let course = load::read_course(&o, &course_name).map_err(|e| e.0).unwrap();
    let free = Shop::open(&roots()[..1]).unwrap();
    if var("VENDORS_CARS", "") == "list" {
        for id in data.cars.cars.iter().filter_map(|c| game::race_draw::car_id(c.id)) {
            let Ok(o) = free.offers(&id) else { continue };
            let n = |k: &str| o.iter().filter(|o| o.item.kind().id == k).count();
            let c = Garage::test(&[&id]).cars.remove(0);
            let p = free.work(&c).unwrap().spec(&free, &c).map(|s| cardb::engine::shown_power(&s).power_ps);
            println!("{id} na_tune {} turbo {} {p:?}", n("na_tune"), n("turbo"));
        }
        return;
    }
    for word in var("VENDORS_CARS", "na_tune:gt2-dcphn,turbo:gt2-nr33n").split(',') {
        let (kind, id) = word.split_once(':').unwrap();
        let item = Item::of(kind, stage).unwrap();
        let key = parts::part_key(kind, stage).unwrap();
        let base = i64::from(free.offers(id).unwrap().iter().find(|o| o.item == item).expect("the car is offered it").price);
        // one roll a tier, every bonus at the middle step and always on, so the houses can be compared
        let (one, works) = if kind == "turbo" { ("GG0", "GG0SG0NG0") } else { ("PG0", "PG0QG0TG0") };
        let mut fits: Vec<(String, Option<String>)> = vec![("Original".into(), None), ("GT2's part".into(), None)];
        for b in vendor::vendors() {
            let mods = match b.grade {
                Grade::Budget => "0",
                Grade::Works => works,
                _ => one,
            };
            fits.push((format!("{} ({})", b.name, b.grade.name()), Some(whole(&format!("{}-{key}-{mods}-2-", b.key)))));
        }
        if kind == "na_tune" {
            for (when, m) in [("always", "PG0"), ("at middle revs", "PGM"), ("at high revs", "PGH")] {
                fits.push((format!("Rauhfeld, its bonus {when}"), Some(whole(&format!("RH-{key}-{m}-2-")))));
            }
        }
        println!("\n{id}, {kind} stage {stage}, {course_name}, mean of {laps} flying laps\npart | price | power | classic | modern");
        for (n, (name, serial)) in fits.iter().enumerate() {
            let mut g = garage(&[id], 1);
            let mut price = 0;
            match serial {
                _ if n == 0 => {}
                None => {
                    g.give_standard(&free, 0, item, true).unwrap();
                    price = base;
                }
                Some(s) => {
                    g.give_graded(&free, 0, s, (Origin::Prize, None), true).unwrap();
                    price = parts::price(base, &parts::decode(s).unwrap().2);
                }
            }
            let w = free.work(&g.cars[0]).unwrap();
            let shown = cardb::engine::shown_power(&w.spec(&free, &g.cars[0]).unwrap());
            let time = |modern: bool| -> String {
                let code = g.cars[0].gt2_code().unwrap();
                let mut rb = data.free_drive_tuned(code, code, &w.tune, &course_name, RaceOptions::default(), 0).map_err(|e| e.0).unwrap();
                rb.tire_wear = TireWear::Off;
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
                    let st = r.frame(&mut world, FrameRecord { command: PadCommand::default(), race_held: 0 });
                    if st.done {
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
                assert_eq!(got.len(), laps, "{id} {name}");
                format!("{:.2}", f64::from(got.iter().sum::<u32>()) / laps as f64 / 1000.0)
            };
            let hp = whole_hp(shown.power_kw() * 1000.0);
            println!("{name} | {price} | {hp} hp at {} | {} | {}", shown.power_rpm, time(false), time(true));
        }
    }
}

/// The strongest parts a vendor can roll of a kind and stage: every set of bonuses it allows, each at its top step (a
/// band up or down), once for each that moves the power in another way.
fn strongest(b: &parts::table::Brand, kind: &str, stage: u8) -> Vec<Make> {
    let pool = parts::mods_of(kind, stage, b.grade);
    let one = |d: &parts::ModDef| -> Vec<String> {
        let steps: &[char] = if d.signed { &['0', 'Z'] } else { &['Z'] };
        steps.iter().flat_map(|s| ['0', 'B', 'M', 'H'].map(|w| format!("{}{s}{w}", d.key))).collect()
    };
    let mut bodies = vec![String::new()];
    for d in pool {
        let more: Vec<String> = bodies.iter().flat_map(|b| one(d).into_iter().map(move |m| format!("{b}{m}"))).collect();
        bodies.extend(more.into_iter().filter(|b| b.len() <= 12));
    }
    let (mut seen, mut out) = (std::collections::BTreeSet::new(), Vec::new());
    for body in bodies {
        let Some(make) = vendor::of_bonuses(b, kind, stage, &body) else { continue };
        let told: Vec<String> = parts::Effect::ALL
            .iter()
            .filter(|e| !matches!(e, parts::Effect::Weight | parts::Effect::RevResponse | parts::Effect::Lag))
            .map(|e| make.mods.iter().flat_map(|m| &m.effects).filter(|x| x.0 == *e).map(|x| x.1).sum::<i32>().to_string())
            .collect();
        if seen.insert(told.join(",")) {
            out.push(make);
        }
    }
    out
}

/// The best roll of every vendor, kind and stage against GT2's own stages and the same vendor's next stage with no bonus,
/// over GT2's cars (`VENDORS_EVERY`: every how many): on the middle car it stays under that next stage.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_best_roll_stays_under_the_next_stage() {
    use game::garage::parts::fit;
    use parts::Totals;
    let every: usize = std::env::var("VENDORS_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let free = Shop::open(&roots()[..1]).unwrap();
    let cars: Vec<String> = free.rows().cars.iter().filter_map(|c| game::race_draw::car_id(c.id)).step_by(every).collect();
    let mid = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
    };
    let mut over = Vec::new();
    for (kind, stages) in parts::table::kinds_in(parts::Family::Engine) {
        for stage in 1..=stages {
            // each car's own power, and its specs with GT2's part of this stage and the next
            let found: Vec<_> = cars
                .iter()
                .filter_map(|id| {
                    let g = garage(&[id], 1);
                    let offers = free.offers(id).ok()?;
                    let spec = |s: u8| {
                        let item = Item::of(kind, s).filter(|i| offers.iter().any(|o| o.item == *i))?;
                        let mut g = g.clone();
                        g.give_standard(&free, 0, item, true).ok()?;
                        free.work(&g.cars[0]).ok()?.spec(&free, &g.cars[0]).ok()
                    };
                    let own = peak_power(&free.work(&g.cars[0]).ok()?.spec(&free, &g.cars[0]).ok()?)?;
                    Some((own, spec(stage)?, spec(stage + 1)))
                })
                .collect();
            if found.is_empty() {
                continue;
            }
            let with = |s: &cardb::RaceSpec, m: &Make| {
                let mut s = s.clone();
                fit(&mut s, &Totals::of([(kind, m)].into_iter()));
                peak_power(&s).unwrap()
            };
            let gain = |a: f64, b: f64| (a / b - 1.0) * 100.0;
            let mut gt2: Vec<f64> = found.iter().map(|(o, s, _)| gain(peak_power(s).unwrap(), *o)).collect();
            println!("{kind:15} {stage} GT2's own: {:+.1}% on {} cars", mid(&mut gt2), found.len());
            for b in vendor::vendors() {
                let makes = strongest(b, kind, stage);
                let next = parts::part_key(kind, stage + 1).and_then(|_| vendor::of_bonuses(b, kind, stage + 1, ""));
                let (mut own, mut same, mut step, mut beat) = (vec![], vec![], vec![], 0);
                for (o, s, n) in &found {
                    let best = makes.iter().map(|m| with(s, m)).fold(0.0, f64::max);
                    own.push(gain(best, *o));
                    same.push(gain(best, peak_power(s).unwrap()));
                    if let (Some(n), Some(next)) = (n, &next) {
                        let up = gain(with(n, next), best);
                        beat += usize::from(up < 0.0);
                        step.push(up);
                    }
                }
                let (of, up) = (step.len(), mid(&mut step));
                println!(
                    "{kind:15} {stage} {:12} {:7} best {:+.1}% on the original, {:+.1}% on GT2's; its next stage, plain: {up:+.1}%, less on {beat} of {of}",
                    b.name, b.grade.name(), mid(&mut own), mid(&mut same)
                );
                if up < 0.0 {
                    over.push(format!("{kind} {stage} {}", b.name));
                }
            }
        }
    }
    assert!(over.is_empty(), "the best roll is over the next stage: {over:?}");
}
