//! The dealer exclusives on the installed titles: every car of a line at its
//! maker's dealer, the prices, the purchase and its refusals, and what each part changes on both physics models.
//!
//! `cargo test --release -p game --test exclusives -- --ignored --nocapture`. `EXCLUSIVES_OUT`: a folder for the table
//! of what each part changes (`parts.tsv`).

use std::path::PathBuf;

use career::parts::exclusive::{Exclusive, LINES, Line};
use career::parts::{Effect, Grade, Totals};
use game::garage::gtauto::{Desk, model};
use game::garage::parts::{At, Origin, cap, fit};
use game::garage::shop::{Buy, Refusal, Shop};
use game::garage::{Garage, OwnedCar, file};
use menu::garage::Units;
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
        .into()
}

/// The serial of the exclusive's copy with every modifier at `step`.
fn copy(l: &Line, p: &Exclusive, step: u8) -> String {
    let make = (0u64..).find_map(|n| {
        let m = l.roll(p, &|_| n.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        m.mods.iter().all(|m| m.step == step).then_some(m)
    });
    career::parts::serial(p.kind, p.stage, &make.unwrap()).unwrap()
}

/// Buys what item `i` needs under it on car 0.
fn buy_needs(g: &mut Garage, shop: &Shop, i: Item) {
    if let Some(n) = i.needs()
        && !g.cars[0].owns_standard(n)
    {
        buy_needs(g, shop, n);
        g.buy_part(shop, 0, n, Buy::Fit, 1).unwrap();
    }
}

/// The stage of `p` car `id` is sold.
fn offered(shop: &Shop, id: &str, p: &Exclusive) -> Option<(Item, u32)> {
    let o = shop.offers(id).ok()?;
    let o = o
        .iter()
        .filter(|o| o.item.kind().id == p.kind && o.item.stage() <= p.stage);
    o.max_by_key(|o| o.item.stage()).map(|o| (o.item, o.price))
}

/// The names of the fields that differ between two printed values.
fn changed(a: &str, b: &str) -> Vec<String> {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    if a.len() != b.len() {
        return vec!["(shape)".into()];
    }
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for (x, y) in a.iter().zip(&b) {
        let depth = x.len() - x.trim_start().len();
        path.retain(|(d, _)| *d < depth);
        if let Some((name, _)) = x.trim().split_once(": ") {
            path.push((depth, name.into()));
        }
        if x != y {
            let p: Vec<&str> = path.iter().map(|(_, n)| n.as_str()).collect();
            out.push(p.join("."));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Whether the part's setting range is wider than the Standard part's on car `id` (the brake balance with the brake
/// controller that opens it).
fn opened(shop: &Shop, l: &Line, p: &Exclusive, id: &str, item: Item) -> bool {
    let what = match p.kind {
        "suspension" => Setting::Spring,
        "transmission" => Setting::Gears,
        "lsd" => Setting::LsdAccel,
        _ => Setting::BrakeBalance,
    };
    let mut g = Garage::test(&[id]);
    g.progress.credits = 10_000_000;
    g.buy_part(shop, 0, item, Buy::Fit, 1).unwrap();
    if what == Setting::BrakeBalance {
        let controller = Item::of("brake_controller", 1).unwrap();
        g.buy_part(shop, 0, controller, Buy::Fit, 1).unwrap();
    }
    let top = |g: &Garage| {
        let w = shop.work(&g.cars[0]).unwrap();
        w.rows(shop, &g.cars[0])
            .unwrap()
            .read(&w.tune, what)
            .unwrap()
            .last()
            .unwrap()
            .max
    };
    let was = top(&g);
    g.give_graded(shop, 0, &copy(l, p, 16), (Origin::Prize, None), true)
        .unwrap();
    top(&g) > was
}

/// Each of the 78 parts on a GT2 car of its line against the Standard part it replaces: every modifier alone changes
/// what the classic model drives with and what the modern model does, and the car stays inside its caps.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn each_part_changes_its_car_on_both_profiles() {
    let shop = Shop::open(&roots()).unwrap();
    let o = ovol::io::Ovol::shared(&roots()[0]).unwrap();
    let data = ClassicData::read(&o).unwrap();
    let rolling = RollingResistance {
        tarmac: 50,
        speed_curve: vec![(0, 4096), (1 << 20, 4096)],
    };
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
    let mut table = vec!["line\tpart\tcar\tas\tprice\tkW Standard\tkW\tkg Standard\tkg\tclassic\tmodern".to_string()];
    let mut quiet = std::collections::BTreeMap::<String, Vec<&str>>::new();
    let (mut opens, mut wide) = (0, 0);
    let mut modern_quiet = std::collections::BTreeSet::new();
    // the spec as race init leaves it (another title's car: without its model's box)
    let spec = |c: &OwnedCar| {
        let mut s = shop.work(c).unwrap().spec(&shop, c).unwrap();
        if let Some(code) = c.id.strip_prefix("gt2-") {
            let code = CarId::from_code(code).unwrap().0;
            return race_init_spec(s, &data.gear_fill, data.model(code).unwrap());
        }
        if c.id.starts_with("gt3-") {
            s.body.weight.0 += vehicle::gt3::RACE_MASS_ADD_KG;
        }
        s
    };
    // the car with the Standard part, and with the exclusive in its place
    let pair = |l: &Line, p: &Exclusive, id: &str, item: Item| {
        let mut g = Garage::test(&[id]);
        g.progress.credits = 10_000_000;
        buy_needs(&mut g, &shop, item);
        g.buy_part(&shop, 0, item, Buy::Fit, 1).unwrap();
        let was = g.cars[0].clone();
        let serial = copy(l, p, 16);
        g.give_graded(&shop, 0, &serial, (Origin::Prize, None), true)
            .unwrap_or_else(|e| panic!("{id} {serial}: {e}"));
        let part = g.part(g.parts_made).unwrap().1.make.clone().unwrap();
        (was, g.cars[0].clone(), part)
    };
    for l in &LINES {
        for p in &l.parts {
            // each modifier alone, on every car
            let cars: Vec<_> = l
                .cars
                .iter()
                .filter_map(|c| Some((*c, offered(&shop, c, p)?)))
                .collect();
            for (id, (item, _)) in &cars {
                let (was, _, make) = pair(l, p, id, *item);
                let a = spec(&was);
                let std = both(&a);
                for m in &make.mods {
                    if matches!(m.effects[0].0, Effect::SettingRange | Effect::BrakeBalanceRange) {
                        opens += usize::from(opened(&shop, l, p, id, *item));
                        wide += 1;
                        continue;
                    }
                    let t: Vec<String> = m.effects.iter().map(|(e, v)| format!("{}:{v}", e.code())).collect();
                    let mut s = a.clone();
                    fit(&mut s, &t.join(",").parse().unwrap());
                    let one = both(&s);
                    if one.0 == std.0 {
                        let what = format!("{} {} {:?} (of {} cars)", l.key, p.name, m.effects[0].0, cars.len());
                        quiet.entry(what).or_default().push(id);
                    } else if one.1 == std.1 {
                        modern_quiet.insert(format!("{:?}", m.effects[0].0));
                    }
                }
            }
            let gt2 = cars.iter().find(|(c, _)| c.starts_with("gt2-"));
            let &(id, (item, price)) = gt2.unwrap_or_else(|| panic!("{}", p.name));
            let (was, now, make) = pair(l, p, id, item);
            assert_eq!(
                shop.fitted(&now, item.kind()).unwrap(),
                Some(item.stage()),
                "{id} {}",
                p.name
            );
            let (std, with) = (both(&spec(&was)), both(&spec(&now)));
            let (classic, modern) = (changed(&std.0, &with.0), changed(&std.1, &with.1));
            let (f0, f1) = (shop.figures(&was).unwrap(), shop.figures(&now).unwrap());
            let n = |x: Option<f64>, d: f64| x.map_or_else(|| "-".into(), |x| format!("{:.1}", x / d));
            table.push(format!(
                "{}\t{}\t{id}\t{} {}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                l.name,
                p.name,
                item.kind().id,
                item.stage(),
                career::parts::price(i64::from(price), &make),
                n(f0.power_w, 1000.0),
                n(f1.power_w, 1000.0),
                n(f0.mass_kg, 1.0),
                n(f1.mass_kg, 1.0),
                classic.join(", "),
                modern.join(", "),
            ));
        }
    }
    println!(
        "{} parts; modifiers the modern car's constants do not show: {modern_quiet:?}",
        table.len() - 1
    );
    if let Some(d) = std::env::var_os("EXCLUSIVES_OUT") {
        std::fs::write(PathBuf::from(d).join("parts.tsv"), table.join("\n") + "\n").unwrap();
    }
    println!("setting ranges opened: {opens} of {wide} cars; no effect on the drive: {quiet:#?}");
    assert_eq!(opens, wide);
    // GT2's race start counts no car below 750 kg (`mass_floor`), so a lighter one drives the same with less weight
    let known: Vec<&str> = quiet.keys().map(|k| k.split(" Weight ").next().unwrap()).collect();
    assert_eq!(known, ["ES1 Feather"]);
}

/// A line's three parts at their best with other graded parts' gains: the spec both models drive keeps the caps, and so
/// do the figures shown, on every car of every line.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_caps_hold_with_exclusives() {
    let shop = Shop::open(&roots()).unwrap();
    let (mut n, mut reached, mut no_parts, mut most) = (0, [0; 3], Vec::new(), 0f64);
    for l in &LINES {
        let makes: Vec<_> = l
            .parts
            .iter()
            .map(|p| career::parts::decode(&copy(l, p, 31)).unwrap().2)
            .collect();
        let t = Totals::of(l.parts.iter().map(|p| p.kind).zip(&makes)).to_string();
        for id in l.cars {
            let c = Garage::test(&[id]).cars.remove(0);
            let Ok(w) = shop.work(&c) else {
                no_parts.push(*id);
                continue;
            };
            let s = w.spec(&shop, &c).unwrap();
            for more in ["", ",0:1500,16:-90000,17:400"] {
                // (an amount given twice is the last one: what the car's other parts could come to)
                let mut x = s.clone();
                fit(&mut x, &format!("{t}{more}").parse().unwrap());
                let power = peak_power(&x).unwrap() / peak_power(&s).unwrap() - 1.0;
                let kg = 1.0 - f64::from(x.body.weight.0) / f64::from(s.body.weight.0);
                let grip = f64::from(x.tire_scales.grip) / 4096.0 - 1.0;
                assert!(
                    power <= cap::POWER + 0.002 && kg <= cap::WEIGHT && grip <= cap::GRIP + 0.0005,
                    "{id}: {power} {kg} {grip}"
                );
                most = most.max(power);
                reached[0] += i32::from(power > cap::POWER - 0.01);
                reached[1] += i32::from(kg > cap::WEIGHT - 0.005);
                reached[2] += i32::from(grip > cap::GRIP - 0.001);
                n += 1;
            }
        }
    }
    println!(
        "{n} specs, at the power, weight and grip caps: {reached:?}; most power +{most}; cars that take no parts: {no_parts:?}"
    );
    assert!(reached[0] > 0 && reached[1] > 0);
}

/// Every car of a line is at the maker's dealer, and each part's price over the line's cars sold new is the draft's.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_line_is_at_its_dealer_at_its_prices() {
    let shop = Shop::open(&roots()).unwrap();
    let mut d = menu::dealers::Dealers::new(roots());
    d.load();
    let lineup = d.lineup().unwrap();
    let (mut not_taken, mut other) = (Vec::new(), Vec::new());
    for l in &LINES {
        let dealer = lineup
            .dealers
            .iter()
            .find(|x| x.id == l.dealer)
            .unwrap_or_else(|| panic!("{}", l.dealer));
        let here: Vec<_> = dealer
            .cars
            .iter()
            .map(|&c| &lineup.cars[c])
            .filter(|c| l.cars.contains(&c.id.as_str()))
            .collect();
        assert_eq!(here.len(), l.cars.len(), "{}", l.name);
        for p in &l.parts {
            let sold = here.iter().filter(|c| matches!(c.sale, catalog::sale::Sale::For(_)));
            let mut prices = Vec::new();
            let mut none = 0;
            for c in sold {
                match offered(&shop, &c.id, p) {
                    Some((_, price)) => prices.push((price * 3, c.id.as_str())),
                    None => none += 1,
                }
            }
            let (lo, hi) = (*prices.iter().min().unwrap(), *prices.iter().max().unwrap());
            // (the list counts the prices the records have; one GT1 car sold by the price rule has a cheaper driveshaft)
            let rule = (l.key, p.kind, lo) == ("GC8", "driveshaft", (9_000, "gt1-car-264"));
            if (lo.0, hi.0) != p.price && !rule {
                other.push(format!(
                    "{} {}: {lo:?} to {hi:?}, the list {:?}",
                    l.key, p.name, p.price
                ));
            }
            if none > 0 {
                not_taken.push(format!("{} {}: {none} of {}", l.key, p.name, none + prices.len()));
            }
        }
    }
    println!("cars sold new that are not offered the part: {not_taken:?}");
    assert!(other.is_empty(), "{other:#?}");
}

/// The purchase and its refusals, in their order; what is bought goes to GT Auto, on cars of its line only, comes off,
/// moves and sells as graded parts do; with graded parts off the page has none to sell.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn bought_at_the_dealer_and_fitted_in_gt_auto() {
    let shop = Shop::open(&roots()).unwrap();
    let l = LINES.iter().find(|l| l.key == "R34").unwrap();
    let gt2: Vec<&str> = l.cars.iter().copied().filter(|c| c.starts_with("gt2-")).collect();
    let gt4 = l
        .cars
        .iter()
        .copied()
        .find(|c| c.starts_with("gt4-") && offered(&shop, c, &l.parts[0]).is_some())
        .unwrap();
    let (yes, no) = (|_: &str| true, |_: &str| false);
    let mut g = Garage::test(&["gt2-nr33n"]);
    g.events.seed = 7;
    let told = |g: &Garage, holds: &dyn Fn(&str) -> bool| {
        let s = g.shelf(&shop, gt2[0], holds, Units::Us).unwrap();
        s.rows.iter().map(|r| r.refused.clone()).collect::<Vec<_>>()
    };
    // a day with the first part in stock, and one without
    let stocked = |g: &mut Garage, want: bool| {
        while g.shelf(&shop, gt2[0], &yes, Units::Us).unwrap().rows[0].price.is_some() != want {
            g.progress.day += 1;
        }
    };
    stocked(&mut g, true);
    let before = g.clone();
    assert!(matches!(
        g.buy_exclusive(&shop, gt2[0], 0, &yes),
        Err(Refusal::NotAnOwner(_))
    ));
    assert!(
        told(&g, &yes)
            .iter()
            .all(|r| r.as_deref().is_some_and(|r| r.starts_with("Only for owners of ")))
    );
    assert!(g.buy_exclusive(&shop, "gt2-nr33n", 0, &yes).is_err(), "no line has it");
    assert!(g.shelf(&shop, "gt2-nr33n", &yes, Units::Us).is_none());
    assert_eq!(g, before);
    // an owner of another title's car of the line is one
    g.cars.push(Garage::test(&[gt4]).cars.remove(0));
    assert!(matches!(
        g.buy_exclusive(&shop, gt2[0], 0, &no),
        Err(Refusal::License(_))
    ));
    g.progress.credits = 1;
    assert!(matches!(
        g.buy_exclusive(&shop, gt2[0], 0, &yes),
        Err(Refusal::Credits { held: 1, .. })
    ));
    g.progress.credits = 10_000_000;
    stocked(&mut g, false);
    assert!(matches!(g.buy_exclusive(&shop, gt2[0], 0, &yes), Err(Refusal::SoldOut(n)) if n <= 10));
    assert!(
        told(&g, &yes)[0]
            .as_deref()
            .is_some_and(|r| r.starts_with("Sold out. New parts in "))
    );
    stocked(&mut g, true);
    let s = g.shelf(&shop, gt2[0], &yes, Units::Us).unwrap();
    assert_eq!((s.rows[0].refused.clone(), s.rows[0].owned), (None, 0));
    let (name, paid) = g.buy_exclusive(&shop, gt2[0], 0, &yes).unwrap();
    assert_eq!((name, Some(paid)), (l.parts[0].name, s.rows[0].price));
    assert_eq!(g.progress.credits, 10_000_000 - paid);
    let (lo, hi) = l.parts[0].price;
    assert!(
        (f64::from(lo) * 0.8..=f64::from(hi) * 1.2).contains(&(paid as f64)),
        "{paid}"
    );
    let id = g.parts_made;
    let (at, p) = g.part(id).unwrap();
    assert_eq!(
        (at, p.grade(), p.origin, p.paid),
        (At::Loose, Grade::Exclusive, Origin::Dealer, Some(paid))
    );
    // gone until the next period, which may have another
    assert!(matches!(
        g.buy_exclusive(&shop, gt2[0], 0, &yes),
        Err(Refusal::SoldOut(_))
    ));
    let row = &g.shelf(&shop, gt2[0], &yes, Units::Us).unwrap().rows[0];
    assert_eq!((row.price, row.owned), (None, 1));
    assert_eq!(file::encode(&g)[4], 11);
    assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
    // not on another line's car; GT Auto says which it fits
    assert!(matches!(g.move_part(&shop, 0, id), Err(Refusal::OtherLine(_))));
    let page = |g: &Garage, car: usize, graded: bool| {
        let mut h = g.clone();
        h.current = Some(car);
        let d = Desk::open(&shop, &h).unwrap();
        let name = str::to_string;
        let m = model(&shop, &h, &d, &[], graded.then_some(&name), Units::Us);
        (d, m)
    };
    let row = |g: &Garage, car: usize, graded: bool| {
        let (d, m) = page(g, car, graded);
        let mut rows = m.rows().chain(&m.loose);
        let named = |r: &&menu::gtauto::PartRow| r.grade == menu::gtauto::Grade::Exclusive && r.maker == l.parts[0].name;
        (d, rows.find(named).cloned())
    };
    let r = row(&g, 0, true).1.expect("with the loose parts");
    assert!(
        matches!(&r.state, menu::gtauto::State::Blocked(w) if w.contains("It fits only a ")),
        "{r:?}"
    );
    // on the line's car: on, off, sold
    let (d, r) = row(&g, 1, true);
    let r = r.unwrap();
    assert_eq!(r.state, menu::gtauto::State::Owned, "{r:?}");
    let was = shop.figures(&g.cars[1]).unwrap();
    let said = g.gtauto(&shop, &d, &menu::gtauto::Outcome::Fit(r.key.clone())).unwrap();
    println!("GT Auto: {said:?}");
    assert_eq!(g.cars[1].graded_on, [id]);
    assert!(shop.figures(&g.cars[1]).unwrap().power_w > was.power_w);
    assert_eq!(row(&g, 1, true).1.unwrap().state, menu::gtauto::State::Fitted);
    assert!(g.sell_part(&shop, 1, id).is_err(), "it is on");
    g.fit_stock(&shop, 1, kind_of(l.parts[0].kind).unwrap()).unwrap();
    assert!(g.cars[1].graded_on.is_empty() && g.part(id).is_some());
    let got = g.sell_part(&shop, 1, id).unwrap();
    assert!(got > 0 && got <= paid / 4 + 1, "{got} of {paid}");
    // sold: the period's copy is at the dealer again, at what it cost
    assert_eq!(
        g.shelf(&shop, gt2[0], &yes, Units::Us).unwrap().rows[0].price,
        Some(paid)
    );
}

/// Every car a line has reads and takes each exclusive it is offered, at the top stage it is sold.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_car_takes_its_lines_parts() {
    let shop = Shop::open(&roots()).unwrap();
    let (mut on, mut off) = (0, std::collections::BTreeMap::<String, usize>::new());
    for l in &LINES {
        for id in l.cars {
            for p in &l.parts {
                let Some((item, _)) = offered(&shop, id, p) else {
                    *off.entry(format!("{} {}", l.key, p.kind)).or_default() += 1;
                    continue;
                };
                let mut g = Garage::test(&[id]);
                g.progress.credits = 10_000_000;
                buy_needs(&mut g, &shop, item);
                let serial = copy(l, p, 16);
                g.give_graded(&shop, 0, &serial, (Origin::Prize, None), true)
                    .unwrap_or_else(|e| panic!("{id} {serial}: {e}"));
                assert_eq!(
                    shop.fitted(&g.cars[0], item.kind()).unwrap(),
                    Some(item.stage()),
                    "{id} {serial}"
                );
                assert!(
                    !g.cars[0].totals().is_empty() && shop.figures(&g.cars[0]).is_some(),
                    "{id}"
                );
                assert_eq!(file::decode(&file::encode(&g)).unwrap(), g, "{id}");
                on += 1;
            }
        }
    }
    println!("{on} fitted; cars not offered the part: {off:?}");
}

/// Writes a career for a scripted visit into `EXCLUSIVES_OUT/career`: two Skylines (R34), the B and A licenses, and a
/// day on which one of the line's parts can be bought and one is sold out. Skipped without the variable.
#[test]
#[ignore = "needs the installed OVol of the titles and EXCLUSIVES_OUT"]
fn a_career_for_a_visit() {
    let Some(out) = std::env::var_os("EXCLUSIVES_OUT") else {
        return;
    };
    let shop = Shop::open(&roots()).unwrap();
    let l = LINES.iter().find(|l| l.key == "R34").unwrap();
    let car = |t: &str| {
        *l.cars
            .iter()
            .find(|c| c.starts_with(t) && offered(&shop, c, &l.parts[1]).is_some())
            .unwrap()
    };
    let mut g = Garage::test(&[car("gt2-"), car("gt4-"), "gt2-nr33n"]);
    g.events.seed = 7;
    g.progress.credits = 500_000;
    for l in ["b", "a"] {
        for k in 0..10 {
            let r = career::license::TestResult {
                grade: Some(2),
                near_misses: 0,
                best: Some((40_000, 8_000)),
            };
            g.events.tests.insert(format!("gt2-event-lj{l}{k:02}"), r);
        }
    }
    let holds = |l: &str| l != "IA";
    let day = |g: &Garage| {
        let s = g.shelf(&shop, car("gt2-"), &holds, Units::Us).unwrap();
        s.rows[1].refused.is_none() && s.rows[2].price.is_none()
    };
    while !day(&g) {
        g.progress.day += 1;
    }
    let dir = PathBuf::from(out).join("career");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(file::FILE), file::encode(&g)).unwrap();
    println!("{} and {}, day {}", car("gt2-"), car("gt4-"), g.progress.day);
}
