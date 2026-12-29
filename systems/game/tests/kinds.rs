//! The kinds of part GT2 never sold on the installed content: that both physics models feel each
//! one, that taking it off leaves the car as it was, what goes with what, GT Auto's stock and pages of them, the save, and
//! the laps of the plan's table.

use std::path::PathBuf;

use career::parts::kinds::{self, DIALS, KINDS};
use career::parts::{self, Effect, Grade, stock};
use game::garage::gtauto::{Desk, model};
use game::garage::parts::{Origin, cap};
use game::garage::shop::{Buy, Refusal, Shop};
use game::garage::{Garage, file};
use classic_core::units::Classic;
use menu::garage::Units;
use menu::gtauto::{Model, Outcome, PartKey, PartRow, State, Which};
use cardb::part_scales::peak_power;
use cardb::race_spec::RaceSpec;
use cardb::shop::{Item, kind_of};
use profile_classic::course::Course;
use profile_classic::input::PadCommand;
use profile_classic::load::{self, ClassicData, RaceOptions};
use profile_classic::resources::TireWear;
use profile_classic::session::{FrameRecord, Runner};
use profile_classic::world::World;
use computer_driver::grip;
use modern_core::state::ModernPhysics;

const NA: &str = "gt2-dcphn";
const TURBO: &str = "gt2-nr33n";

fn roots() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    ["gt2", "gt1", "gt3", "gt4"]
        .map(|t| PathBuf::from(&home).join(".cache/gt-legacy/ovol").join(t))
        .into_iter()
        .filter(|p| p.is_dir())
        .collect()
}

fn shop() -> Shop {
    Shop::open(&roots()).unwrap().maker_stages(true).engine_vendors(true).part_kinds(true).rev_parts(true)
}

fn garage(cars: &[&str], seed: u64) -> Garage {
    let mut g = Garage::test(cars);
    g.progress.credits = 1_000_000_000_000;
    g.events.seed = seed;
    g
}

fn page(shop: &Shop, g: &Garage) -> Model {
    let d = Desk::open(shop, g).unwrap();
    let m = model(shop, g, &d, &[], Some(&str::to_string), Units::Metric);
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

/// The first maker's `kind` at `stage` with no luck in it: its first bonus at the lowest step.
fn plain(kind: &str, stage: u8) -> String {
    let b = kinds::makers(kind)[0];
    let key = parts::part_key(kind, stage).unwrap();
    let mods = if b.grade == Grade::Budget { "0".to_string() } else { format!("{}00", parts::mods_of(kind, stage, b.grade)[0].key) };
    whole(&format!("{}-{key}-{mods}-2-", b.key))
}

fn spec(shop: &Shop, g: &Garage) -> RaceSpec {
    shop.work(&g.cars[0]).unwrap().spec(shop, &g.cars[0]).unwrap()
}

struct Track {
    data: ClassicData,
    course: Course,
}

impl Track {
    fn open() -> Track {
        let o = ovol::io::Ovol::shared(&roots()[0]).unwrap();
        let data = ClassicData::read(&o).map_err(|e| e.0).unwrap();
        let course = load::read_course(&o, "laguna").map_err(|e| e.0).unwrap();
        Track { data, course }
    }

    /// The race of the garage's first car alone, on its line, `kg` heavier.
    fn world(&self, shop: &Shop, g: &Garage, modern: bool, kg: u16) -> World<Classic> {
        let c = &g.cars[0];
        let (code, w) = (c.gt2_code().unwrap(), shop.work(c).unwrap());
        let mut rb = self.data.free_drive_tuned(code, code, &w.tune, "laguna", RaceOptions::default(), 0).map_err(|e| e.0).unwrap();
        rb.tire_wear = TireWear::Off;
        game::garage::parts::fit(&mut rb.entries[0].spec, &c.totals());
        rb.entries[0].spec.body.weight.0 += i32::from(kg);
        let mut world = load::build_world(&self.data.tables, &self.course, &rb).map_err(|e| e.0).unwrap();
        if modern {
            let k = physics::ModernKnobs::default().globals().unwrap();
            modern_core::state::select(&mut world, Some(ModernPhysics::with_globals(120, 0, k)));
        }
        world
    }

    /// Its sideways grip at 72 and 180 km/h, its braking from 160 (g), its pull at 72 km/h (m/s2) and its top speed (km/h),
    /// measured on a flat plane. Grip at 180 moves by a twentieth with a kilogram, so it is the mean of `n` weights.
    fn grip(&self, shop: &Shop, g: &Garage, modern: bool, n: u16) -> [f64; 5] {
        let mut sum = [0.0; 5];
        for kg in 0..n {
            let w = self.world(shop, g, modern, kg);
            let r = grip::measure(&w, 0, 0).unwrap();
            let x = [r.side[1] / grip::G, r.side[3] / grip::G, r.brake / grip::G, r.pull_at(20.0), r.top * 3.6];
            sum = std::array::from_fn(|i| sum[i] + x[i] / f64::from(n));
        }
        sum
    }

    /// GT2's AI driver alone with the garage's first car: the times of `laps` flying laps, and how far round it was after
    /// 900 frames (as text, to compare).
    fn drive(&self, shop: &Shop, g: &Garage, modern: bool, laps: usize) -> (Vec<u32>, String) {
        let mut world = self.world(shop, g, modern, 0);
        world.cars.entrant.rows[0].autopilot = true;
        let mut r = Runner::new();
        let (mut lap, mut line, mut got, mut at) = (0i16, 0u32, Vec::new(), String::new());
        for n in 0..(laps as u32 + 2) * 30 * 300 {
            let st = r.frame(&mut world, FrameRecord { command: PadCommand::default(), race_held: 0 });
            if n == 900 {
                at = format!("{:?}", world.cars.body.rows[0].position);
                if laps == 0 {
                    break;
                }
            }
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
            if laps > 0 && got.len() >= laps {
                break;
            }
        }
        (got, at)
    }
}

/// Each kind moves the car in both models, and off again is the car as it was: the garage, its spec and its drive.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn both_models_feel_every_kind_and_off_is_the_car_as_it_was() {
    let (shop, t) = (shop(), Track::open());
    for id in [NA, TURBO] {
        let new = garage(&[id], 1);
        let was = [false, true].map(|m| t.drive(&shop, &new, m, 0).1);
        let before = spec(&shop, &new);
        for k in &KINDS {
            for stage in 1..=k.stages() {
                let mut g = new.clone();
                let r = g.give_graded(&shop, 0, &plain(k.id, stage), (Origin::Prize, None), true);
                if id == TURBO && k.id == "supercharger" {
                    assert!(matches!(r, Err(Refusal::Cannot(_))), "{r:?}");
                    assert_eq!(g, new, "a refused part changes nothing");
                    continue;
                }
                let n = r.unwrap_or_else(|e| panic!("{id} {} {stage}: {e}", k.id));
                assert!(spec(&shop, &g) != before, "{} {stage}", k.id);
                for (modern, was) in [false, true].into_iter().zip(&was) {
                    assert_ne!(t.drive(&shop, &g, modern, 0).1, *was, "{id} {} {stage} modern {modern}", k.id);
                }
                // its settings too, then off
                for d in kinds::dials_of(k.id) {
                    let on = spec(&shop, &g);
                    assert!(g.cars[0].set_dial(d, d.range.1));
                    assert!(spec(&shop, &g) != on, "{}", d.name);
                }
                assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
                g.take_off(&shop, 0, k.id).unwrap();
                assert!(g.cars[0].graded_on.is_empty() && g.cars[0].dials.is_empty() && g.cars[0].setup == new.cars[0].setup);
                assert!(spec(&shop, &g) == before);
                assert_eq!([false, true].map(|m| t.drive(&shop, &g, m, 0).1), was);
                g.sell_part(&shop, 0, n).unwrap();
                assert_eq!(g.cars, new.cars);
            }
        }
    }
}

/// A supercharger and a turbo kit take each other's place, and so do a final drive and a gearbox that has one; what comes
/// off stays the player's.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn what_does_not_go_together_comes_off() {
    let shop = shop();
    let data = Track::open().data;
    // an NA car that is sold a turbo kit
    let turbos = |id: &str| shop.offers(id).is_ok_and(|o| o.iter().any(|o| o.item.kind().id == "turbo"));
    let na = data
        .cars
        .cars
        .iter()
        .filter_map(|c| game::race_draw::car_id(c.id))
        .find(|id| turbos(id) && shop.kind_barred(&garage(&[id], 1).cars[0], "supercharger").is_ok_and(|b| b.is_none()))
        .expect("an NA car with a turbo kit");
    let mut g = garage(&[&na], 1);
    let turbo = kind_of("turbo").unwrap();
    g.give_standard(&shop, 0, Item::of("turbo", 1).unwrap(), true).unwrap();
    let sc = g.give_graded(&shop, 0, &plain("supercharger", 2), (Origin::Prize, None), false).unwrap();
    let off = |g: &Garage, kind: &str, n: u8| -> Vec<String> {
        let m = page(&shop, g);
        let r = rows(&m, kind).into_iter().find(|r| r.key.stage == n && r.state == State::Owned).unwrap().clone();
        r.off.iter().map(|o| o.kind.clone()).collect()
    };
    assert_eq!(off(&g, "supercharger", 2), ["turbo"]);
    g.fit_graded(&shop, 0, sc).unwrap();
    assert_eq!((shop.fitted(&g.cars[0], turbo).unwrap(), g.cars[0].graded_on.clone()), (Some(0), vec![sc]));
    assert_eq!(off(&g, "turbo", 1), ["supercharger"]);
    g.fit_part(&shop, 0, Item::of("turbo", 1).unwrap()).unwrap();
    assert_eq!((shop.fitted(&g.cars[0], turbo).unwrap(), g.cars[0].graded_on.len(), g.cars[0].parts.len()), (Some(1), 0, 2));

    let mut g = garage(&[NA], 1);
    let fd = g.give_graded(&shop, 0, &plain("final_drive", 1), (Origin::Prize, None), true).unwrap();
    let bars = g.give_graded(&shop, 0, &plain("anti_roll_bars", 1), (Origin::Prize, None), true).unwrap();
    g.give_standard(&shop, 0, Item::of("transmission", 3).unwrap(), true).unwrap();
    assert_eq!(g.cars[0].graded_on, [bars], "the other parts stay");
    let e = g.fit_graded(&shop, 0, fd);
    assert!(matches!(e, Err(Refusal::Cannot(_))), "{e:?}");
    let m = page(&shop, &g);
    assert!(rows(&m, "final_drive").iter().all(|r| r.key.stage == 0 || matches!(r.state, State::Blocked(_))));
    // and back on once the car's own gearbox is
    g.fit_stock(&shop, 0, kind_of("transmission").unwrap()).unwrap();
    g.fit_graded(&shop, 0, fd).unwrap();
    assert_eq!(g.cars[0].graded_on, [fd, bars]);

    // an engine has one set of camshafts
    let mut g = garage(&[NA], 1);
    let cams = g.give_graded(&shop, 0, &plain("camshafts", 1), (Origin::Prize, None), true).unwrap();
    let torque = g.give_graded(&shop, 0, &plain("torque_camshafts", 1), (Origin::Prize, None), false).unwrap();
    assert_eq!(off(&g, "torque_camshafts", 1), ["camshafts"]);
    g.fit_graded(&shop, 0, torque).unwrap();
    assert_eq!((g.cars[0].graded_on.clone(), off(&g, "camshafts", 1)), (vec![torque], vec!["torque_camshafts".to_string()]));
    g.fit_graded(&shop, 0, cams).unwrap();
    assert_eq!((g.cars[0].graded_on.clone(), g.cars[0].parts.len()), (vec![cams], 2));
}

/// The Dodge Charger of 1971 makes its power at 4,800 rpm and GT2 has it rev to 7,000: the limiter takes the limit and the
/// automatic's shift down together, up it leaves the shift, and the car pulls better for it.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn a_rev_limiter_moves_the_redline() {
    let (shop, t) = (shop(), Track::open());
    let mut g = garage(&["gt2-dcc1n"], 1);
    let revs = |g: &Garage| {
        let s = t.world(&shop, g, false, 0).cars.spec.rows[0].clone();
        (s.engine.rev_limit.0, s.drivetrain.shift_rpm.0)
    };
    let laps = |g: &Garage| [false, true].map(|m| t.drive(&shop, g, m, 3).0.iter().sum::<u32>() as f64 / 3000.0);
    let (was, own) = (laps(&g), peak_power(&spec(&shop, &g)).unwrap());
    assert_eq!(revs(&g), (7000, 6500));
    g.give_graded(&shop, 0, &plain("rev_limiter", 1), (Origin::Prize, None), true).unwrap();
    let d = kinds::dials_of("rev_limiter").next().unwrap();
    let mut seen = Vec::new();
    for s in [0, -2, -4, -6, -8, 4] {
        g.cars[0].set_dial(d, s);
        seen.push(revs(&g));
        println!("step {s}: limit and shift {:?}, laps {:.2?} against {was:.2?}", revs(&g), laps(&g));
    }
    assert_eq!(seen, [(6500, 6000), (6000, 5500), (5500, 5000), (5000, 4500), (4500, 4000), (7500, 6500)]);
    g.cars[0].set_dial(d, -4);
    assert!((peak_power(&spec(&shop, &g)).unwrap() / own - 1.0).abs() < 0.01, "the limit is past its power");
    assert!(laps(&g).iter().zip(was).all(|(now, was)| *now < was));
    let mut seen = Vec::new();
    for stage in 1..=3 {
        for set in [0, -4] {
            g.cars[0].set_dial(d, set);
            g.give_graded(&shop, 0, &plain("torque_camshafts", stage), (Origin::Prize, None), true).unwrap();
            println!("torque camshafts {stage}, step {set}: {:?}, laps {:.2?}", revs(&g), laps(&g));
        }
        g.cars[0].set_dial(d, 0);
        seen.push(revs(&g).0);
    }
    assert!(seen.windows(2).all(|w| w[1] < w[0]) && seen[0] < 6500, "{seen:?}");
}

/// Cars of every title are sold every kind on any day, by at least one maker at every stage, and what a car may not have on
/// says why.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn every_car_finds_every_kind_on_any_day() {
    let shop = shop();
    let mut cars = vec![NA.to_string(), TURBO.into()];
    // (the dealers' lines name cars of every title)
    for title in ["gt1-", "gt2-", "gt3-", "gt4-"] {
        let all: Vec<&str> = parts::exclusive::LINES.iter().flat_map(|l| l.cars.iter().copied()).filter(|c| c.starts_with(title)).collect();
        assert!(all.len() > 3, "{title}");
        cars.extend([0, all.len() / 2, all.len() - 1].map(|k| all[k].to_string()));
    }
    for (n, id) in cars.iter().enumerate() {
        let mut g = garage(&[id], n as u64 + 1);
        let before = spec(&shop, &g);
        for day in [1, 10, 250, 2000] {
            g.progress.day = day;
            let s = g.stock_for(&shop, 0).unwrap();
            for k in &KINDS {
                for stage in 1..=k.stages() {
                    assert!(s.iter().any(|s| s.kind == k.id && s.stage == stage), "{id} day {day} {} {stage}", k.id);
                }
            }
        }
        let m = page(&shop, &g);
        for k in &KINDS {
            let of = rows(&m, k.id);
            assert!(m.kind(k.id).unwrap().1.offered && of[0].state == State::Fitted, "{id} {}", k.id);
            let barred = shop.kind_barred(&g.cars[0], k.id).unwrap().is_some();
            assert!(of[1..].iter().all(|r| (r.state == State::ForSale) != barred), "{id} {}", k.id);
            let Some(r) = of.iter().find(|r| r.state == State::ForSale) else { continue };
            let Which::Stock(serial) = &r.key.which else { panic!("{r:?}") };
            g.buy_graded(&shop, 0, serial, Buy::Fit).unwrap();
            assert!(spec(&shop, &g) != before, "{id} {}", k.id);
        }
        assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
        for k in &KINDS {
            if g.cars[0].graded_of(k.id).is_some() {
                g.take_off(&shop, 0, k.id).unwrap();
            }
        }
        assert!(spec(&shop, &g) == before, "{id}");
    }
}

/// Without the kinds (a recording from before them) the page and the stock are what they were, with them the old kinds'
/// parts are the same ones.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_old_kinds_stock_and_page_are_as_they_were() {
    let (with, without) = (shop(), shop().part_kinds(false));
    let before_revs = shop().rev_parts(false);
    for seed in 1..15 {
        let mut g = garage(&[NA], seed);
        g.progress.day = seed as u32 * 10;
        let old = g.stock_for(&without, 0).unwrap();
        let mut new = g.stock_for(&with, 0).unwrap();
        assert!(new.len() > old.len() && old.iter().all(|s| !kinds::is(s.kind)));
        new.truncate(old.len());
        assert_eq!(new, old);
        let (a, b) = (page(&without, &g), page(&with, &g));
        assert_eq!((a.kinds.len(), b.kinds.len()), (22, 34));
        // (a recording from before the two that take the revs down)
        let mid = page(&before_revs, &g);
        assert!(mid.kinds.len() == 32 && mid.kinds.iter().all(|k| !kinds::REVS.contains(&k.id.as_str())));
        assert!(g.stock_for(&before_revs, 0).unwrap().iter().all(|s| !kinds::REVS.contains(&s.kind)));
        for k in &a.kinds {
            assert_eq!(Some(k), b.kind(&k.id).map(|k| k.1));
        }
        assert!(stock::stock(3, &|w| g.events.draw64(w)).iter().all(|s| !kinds::is(s.kind)));
    }
}

/// The car's caps hold with everything on, ballast is outside the cap on weight, and an event that limits the weight sees
/// the car heavier.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_caps_hold_with_everything_on() {
    let shop = shop().maker_stages(false);
    let was = spec(&shop, &garage(&[NA], 1));
    let mut g = garage(&[NA], 1);
    for s in ["KR-CS0-PZ0RZ0-2-", "CV-AF0-TZ0PZ0QZ0-2-", "CV-EM0-PZ0QZ0WZ0-2-", "HD-SC3-PZ0QZ0TZ0-2-", "CV-NA3-PZ0QZ0TZ0-2-", "TK-WG3-DZ0AZ0WZ0-2-", "TK-FB0-FZ0DZ0WZ0-2-", "BD-WH0-7Z0SZ0WZ0-2-", "BD-AR2-FZ0RZ0WZ0-2-"] {
        g.give_graded(&shop, 0, &whole(s), (Origin::Prize, None), true).unwrap_or_else(|e| panic!("{s}: {e}"));
    }
    let on = spec(&shop, &g);
    let mut stock_car = garage(&[NA], 1);
    stock_car.give_standard(&shop, 0, Item::of("na_tune", 3).unwrap(), true).unwrap();
    let standard = spec(&shop, &stock_car);
    let gain = peak_power(&on).unwrap() / peak_power(&standard).unwrap();
    assert!(gain <= 1.0 + cap::POWER + 0.002, "{gain}");
    let area = f64::from(was.body.width.0) * 0.95 * f64::from(was.body.height.0) / 1e6;
    let added: i32 = (0..2).map(|a| on.body.downforce[a].0 - was.body.downforce[a].0).sum();
    let grip = area * 0.4 * f64::from(added) / 100.0 * 44.704 * 44.704 / (f64::from(was.body.weight.0) * 9.81);
    println!("power {gain:.3} of the Standard parts', downforce +{added} is {:.1}% of the weight at 100 mph", grip * 100.0);
    assert!(added > 0 && grip <= cap::GRIP + 1e-9);
    let m = page(&shop, &g);
    assert!(m.limit >= 1.0);

    let mut g = garage(&[NA], 1);
    let kg = |g: &Garage| shop.figures(&g.cars[0]).unwrap().mass_kg.unwrap();
    let light = kg(&g);
    g.give_graded(&shop, 0, &plain("ballast", 1), (Origin::Prize, None), true).unwrap();
    assert_eq!(kg(&g), light + 50.0);
    let facts = game::events::book::Facts::of(&shop, &g.cars[0], None).unwrap();
    assert_eq!((facts.weight_kg, facts.tuning_parts, facts.supercharger), (Some(light as i64 + 50), false, false));
    let rear = spec(&shop, &g).body.front_weight.0;
    g.cars[0].set_dial(&DIALS[3], 4);
    let front = spec(&shop, &g).body.front_weight.0;
    assert!(rear < was.body.front_weight.0 && front > was.body.front_weight.0, "{rear} {} {front}", was.body.front_weight.0);
    g.give_graded(&shop, 0, &plain("supercharger", 1), (Origin::Prize, None), true).unwrap();
    let facts = game::events::book::Facts::of(&shop, &g.cars[0], None).unwrap();
    assert!(facts.tuning_parts && facts.supercharger && !facts.turbo);
}

/// The settings on the page: the steps, the ends, Start's reset, Revert; they are in the save and in a race's request.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn the_page_sets_a_wing_and_bars() {
    let shop = shop();
    let mut g = garage(&[NA], 1);
    for k in ["wing", "anti_roll_bars", "final_drive", "ballast"] {
        g.give_graded(&shop, 0, &plain(k, 1), (Origin::Prize, None), true).unwrap();
    }
    let d = Desk::open(&shop, &g).unwrap();
    let see = |g: &Garage| model(&shop, g, &d, &[], Some(&str::to_string), Units::Metric);
    let m = see(&g);
    let row = |m: &Model, name: &str| {
        let r = m.sets.iter().flat_map(|t| &t.rows).filter(|r| r.name == name).collect::<Vec<_>>();
        assert!(!r.is_empty(), "{name}");
        r[r.len() - 1].clone()
    };
    for t in &m.sets {
        println!("{}: {:?}", t.name, t.rows.iter().map(|r| (&r.name, r.cells.iter().map(|c| (&c.least, &c.text, &c.most)).collect::<Vec<_>>())).collect::<Vec<_>>());
    }
    let came = g.cars[0].totals();
    let step = |g: &mut Garage, r: &menu::gtauto::SetRow, at: u8, by: i32| {
        g.gtauto(&shop, &d, &Outcome::Step { setting: r.setting, at, by }).unwrap();
    };
    let (wing, bars) = (row(&m, "Wing angle"), row(&m, "Anti-roll bars"));
    assert_eq!((wing.cells.len(), bars.cells.len(), m.changed), (1, 2, false));
    step(&mut g, &wing, 0, 99);
    step(&mut g, &bars, 1, -2);
    let t = g.cars[0].totals();
    assert_eq!(t.get(Effect::RearDownforce), came.get(Effect::RearDownforce) * 3 / 2);
    assert!(t.get(Effect::RearRoll) < came.get(Effect::RearRoll) && t.get(Effect::FrontRoll) == came.get(Effect::FrontRoll));
    assert_eq!(g.drive_request("-").unwrap().parts, t);
    assert_eq!(file::decode(&file::encode(&g)).unwrap(), g);
    let m = see(&g);
    assert!(m.changed && row(&m, "Wing angle").cells[0].value == 5);
    g.gtauto(&shop, &d, &Outcome::Reset(vec![bars.setting])).unwrap();
    assert_eq!(g.cars[0].totals().get(Effect::RearRoll), came.get(Effect::RearRoll));
    g.gtauto(&shop, &d, &Outcome::Revert).unwrap();
    assert_eq!(g.cars[0].totals(), came);
    // off and on again by the page: as the part came
    step(&mut g, &wing, 0, 3);
    let id = g.cars[0].graded_of("wing").unwrap().id;
    let key = |stage, which| PartKey { kind: "wing".into(), stage, which };
    g.gtauto(&shop, &d, &Outcome::Fit(key(0, Which::Standard))).unwrap();
    assert!(g.cars[0].graded_of("wing").is_none() && see(&g).sets[3].rows.iter().all(|r| r.name != "Wing angle"));
    g.gtauto(&shop, &d, &Outcome::Fit(key(1, Which::Owned(id)))).unwrap();
    assert_eq!(g.cars[0].totals(), came);
}

/// A new kind's part moves to another car and sells as the other makers' parts do, and counts in what its car brings.
#[test]
#[ignore = "needs the installed OVol of the titles"]
fn parts_move_and_sell() {
    let shop = shop();
    let mut g = garage(&[NA, TURBO], 1);
    let s = g.stock_for(&shop, 0).unwrap().into_iter().find(|s| s.kind == "wing").unwrap();
    let serial = parts::serial(s.kind, s.stage, &s.make).unwrap();
    let paid = g.buy_graded(&shop, 0, &serial, Buy::Fit).unwrap();
    let id = g.cars[0].parts[0].id;
    assert!(g.move_part(&shop, 1, id).is_err() && g.part_quote(&shop, 0, id).is_err(), "it is on its car");
    assert_eq!(game::garage::sell::parts_worth(&roots()[0], &g.cars[0]).unwrap(), paid as u64);
    g.take_off(&shop, 0, "wing").unwrap();
    g.move_part(&shop, 1, id).unwrap();
    g.fit_graded(&shop, 1, id).unwrap();
    g.take_off(&shop, 1, "wing").unwrap();
    assert_eq!(g.sell_part(&shop, 1, id).unwrap(), paid / 4);
    assert!(g.cars.iter().all(|c| c.parts.is_empty()));
}

/// GT2's AI driver alone on Laguna Seca with each kind on an NA and a turbo car, on both physics models: the mean of three
/// flying laps. Prints the table.
#[test]
#[ignore = "a measurement; some minutes"]
fn laps_by_kind() {
    let (shop, t) = (shop(), Track::open());
    for id in [NA, TURBO] {
        let new = garage(&[id], 1);
        let mean = |g: &Garage, modern| {
            let v = t.drive(&shop, g, modern, 3).0;
            assert_eq!(v.len(), 3, "{id}");
            f64::from(v.iter().sum::<u32>()) / 3000.0
        };
        let was = [false, true].map(|m| mean(&new, m));
        println!("\n{id}: classic {:.2}, modern {:.2}\npart | setting | classic | modern | classic g at 72, 180, braking, pull at 72, top | modern | power, weight", was[0], was[1]);
        let held = [false, true].map(|m| t.grip(&shop, &new, m, 24));
        println!("as it was: {held:.2?}");
        for k in &KINDS {
            for stage in 1..=k.stages() {
                let mut g = new.clone();
                if g.give_graded(&shop, 0, &plain(k.id, stage), (Origin::Prize, None), true).is_err() {
                    continue;
                }
                let mut ways: Vec<(String, Garage)> = vec![("as it comes".into(), g.clone())];
                for d in kinds::dials_of(k.id) {
                    for s in [d.range.0, d.range.1].into_iter().filter(|s| *s != 0) {
                        let mut h = g.clone();
                        h.cars[0].set_dial(d, s);
                        ways.push((format!("{} {s:+}", d.name), h));
                    }
                }
                for (how, g) in ways {
                    let f = shop.figures(&g.cars[0]).unwrap();
                    let d = [false, true].map(|m| mean(&g, m) - was[usize::from(m)]);
                    let h = [false, true].map(|m| {
                        let (now, was) = (t.grip(&shop, &g, m, 24), held[usize::from(m)]);
                        let d: [f64; 5] = std::array::from_fn(|i| now[i] - was[i]);
                        format!("{:+.2} {:+.2} {:+.2} {:+.2} {:+.0}", d[0], d[1], d[2], d[3], d[4])
                    });
                    println!("{} {stage} | {how} | {:+.2} | {:+.2} | {} | {} | {:.0} W, {:.0} kg", k.name, d[0], d[1], h[0], h[1], f.power_w.unwrap_or(0.0), f.mass_kg.unwrap_or(0.0));
                }
            }
        }
    }
}
