//! GT3's events as the generic career records (`title_gt3::career`), from the player's disc:
//! the counts, the codec round trip, and every car and course ID looked up in an installed OVol.
//!
//! `cargo test -p title-gt3 --test career -- --ignored --nocapture`. `GT3_DISC` (the PAL image), `GT3_INSTALLED`
//! (the OVol root, default `~/.cache/gt-legacy/ovol/gt3`; skipped with a note when absent). `EVENTS_OUT`: a folder
//! for `gt3-events.tsv`, the numbers the doc is written from (game data: never in git).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ovol::format::codec::{decode_record, encode_record};
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::Course;
use ovol::models::records::event::{Event, Param};
use ovol::models::records::value::Value;
use title_gt3::career::{CareerTables, career_records, event_id, license_id};
use title_gt3::vol::Gt3Disc;

fn var(name: &str, default: PathBuf) -> PathBuf {
    std::env::var_os(name).map_or(default, PathBuf::from)
}

fn param<'a>(p: &'a [Param], name: &str) -> Option<&'a Value> {
    p.iter().find(|x| x.name == name).map(|x| &x.value)
}

fn int(p: &[Param], name: &str) -> Option<i64> {
    match param(p, name) {
        Some(Value::Int(v)) => Some(*v),
        _ => None,
    }
}

fn texts(p: &[Param], name: &str) -> Vec<String> {
    match param(p, name) {
        Some(Value::List(v)) => v
            .iter()
            .filter_map(|x| match x {
                Value::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect(),
        Some(Value::Text(t)) => vec![t.clone()],
        _ => Vec::new(),
    }
}

fn key(id: &str, kind: Kind) -> Key {
    Key {
        id: id.into(),
        kind: kind.tag(),
        sub: 0,
    }
}

/// One line per event: what the money table and the counts of eligible cars are made from.
fn line(e: &Event, price: &dyn Fn(&str) -> String) -> String {
    let scale = int(&e.rewards.params, "scale").unwrap_or(1);
    let money: Vec<String> = e
        .rewards
        .credits_by_place
        .iter()
        .map(|c| (i64::from(*c) * scale).to_string())
        .collect();
    let prizes: Vec<String> = e
        .rewards
        .prizes
        .iter()
        .map(|p| format!("{}={}", p.car, price(&p.car)))
        .collect();
    let rules: Vec<String> = e.rules.iter().map(|r| format!("{}={:?}", r.name, r.value)).collect();
    format!(
        "{}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        e.id,
        e.kind,
        e.group.as_deref().unwrap_or("-"),
        e.license.as_deref().unwrap_or("-"),
        e.races.len(),
        e.races[0].laps.unwrap_or(0),
        money.join(","),
        e.rewards.bonus.map_or(0, |b| i64::from(b) * scale),
        prizes.join(","),
        rules.join(";"),
    )
}

/// The opponents' entry codes of every GT Mode race row.
fn got_entries(t: &CareerTables) -> Vec<&String> {
    t.races
        .values()
        .filter(|r| r.cars > 1 && !r.code.starts_with(['A', 'd']))
        .flat_map(|r| &r.entries)
        .collect()
}

#[test]
#[ignore = "needs a GT3 disc image"]
fn events_from_the_disc() {
    let Some(path) = std::env::var_os("GT3_DISC").map(PathBuf::from).filter(|p| p.is_file()) else {
        eprintln!("SKIP: GT3_DISC does not name a GT3 disc image");
        return;
    };
    let img = Image::open(&path).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let t = CareerTables::read(&gt3).expect("the tables");
    let got = career_records(&t).expect("the records");

    for e in &got.events {
        let b = encode_record(e).expect("encode");
        assert_eq!(&decode_record::<Event>(&b, "event").expect("decode"), e);
    }
    let mut kinds: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    let mut rules: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &got.events {
        let k = kinds.entry(format!("{:?}", e.kind)).or_default();
        *k = (k.0 + 1, k.1 + e.races.len());
        *groups
            .entry(format!("{:?} {}", e.kind, e.group.as_deref().unwrap_or("-")))
            .or_default() += 1;
        for r in &e.rules {
            *rules.entry(r.name.as_str()).or_default() += 1;
        }
    }
    println!(
        "event rows {}, opponents' rows {}, car labels with a car file {}",
        t.races.len(),
        t.presets.len(),
        t.car_of.len()
    );
    println!("events by kind (events, races): {kinds:?}");
    println!("by group: {groups:?}");
    println!("entry rules: {rules:?}");
    let lists: BTreeMap<usize, usize> = t.prizes.values().fold(BTreeMap::new(), |mut m, p| {
        *m.entry(p.len()).or_default() += 1;
        m
    });
    let even = t
        .prizes
        .values()
        .filter(|p| p.windows(2).all(|w| w[0].weight == w[1].weight))
        .count();
    println!(
        "awards {}, licenses {}; prize sets by size {lists:?}, {even} with even odds",
        got.awards.len(),
        got.licenses.len()
    );
    let entries: Vec<&String> = got_entries(&t);
    let tuned = entries
        .iter()
        .filter(|e| t.presets.get(**e).is_some_and(|p| p.tuned))
        .count();
    println!("opponents named {}: {tuned} with parts of their own", entries.len());
    let mut sizes: BTreeMap<u8, usize> = BTreeMap::new();
    t.races.values().for_each(|r| *sizes.entry(r.cars).or_default() += 1);
    println!("rows by cars on the grid: {sizes:?}");
    if let Some(d) = std::env::var_os("EVENTS_OUT").map(PathBuf::from) {
        let s: String = t.listed.iter().map(|l| format!("{}\t{:?}\n", l.key, l.names)).collect();
        std::fs::write(d.join("gt3-menu.tsv"), s).expect("menu file");
    }
    let unnamed: Vec<&str> = got
        .events
        .iter()
        .filter(|e| e.names.is_empty())
        .map(|e| e.id.as_str())
        .collect();
    let langs: BTreeSet<&str> = got
        .events
        .iter()
        .flat_map(|e| e.names.iter().map(|n| n.0.as_str()))
        .collect();
    println!("languages {langs:?}; events with no name: {unnamed:?}");
    assert_eq!(
        unnamed.len(),
        3,
        "every listed event is named; the machine tests are not in the lists"
    );

    let kind = |k: &str| kinds.get(k).copied().unwrap_or_default();
    assert_eq!(kind("Series"), (27, 184));
    assert_eq!(kind("Race"), (113, 113));
    assert_eq!(kind("Rally"), (30, 30));
    assert_eq!(kind("Endurance"), (10, 10));
    assert_eq!(kind("LicenseTest"), (48, 48));
    assert_eq!(kind("MachineTest"), (3, 3));
    assert!(got.licenses.iter().all(|l| l.tests.len() == 8));
    assert!(sizes.keys().all(|&n| n <= 6), "no grid above six cars");

    // known apart from the mapping: the first cup, and the two races run against the clock
    let sunday = got
        .events
        .iter()
        .find(|e| e.id == event_id("Gsunday_e_0001"))
        .expect("the Sunday Cup");
    assert!(
        sunday.names.iter().any(|n| n.1.contains("Sunday Cup")),
        "{:?}",
        sunday.names
    );
    let clock: Vec<&str> = got
        .events
        .iter()
        .filter(|e| int(&e.races[0].params, "time_limit_min") == Some(120))
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(clock.len(), 2, "{clock:?}");
    assert!(clock.iter().all(|c| c.contains("2h")), "{clock:?}");

    let events: BTreeSet<&str> = got.events.iter().map(|e| e.id.as_str()).collect();
    let licenses: BTreeSet<String> = ["B", "A", "IB", "IA", "S", "R"].iter().map(|l| license_id(l)).collect();
    assert!(got.events.iter().flat_map(|e| &e.license).all(|l| licenses.contains(l)));
    for a in &got.awards {
        let ids = texts(&a.condition, "events");
        assert!(ids.iter().all(|r| events.contains(r.as_str())), "{}", a.id);
        assert!(
            !ids.is_empty() || int(&a.condition, "share_pct").is_some(),
            "{}: nothing to win",
            a.id
        );
    }

    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let root = var("GT3_INSTALLED", home.join(".cache/gt-legacy/ovol/gt3"));
    if !root.is_dir() {
        eprintln!(
            "SKIP: no installed OVol at {}; the IDs are not looked up",
            root.display()
        );
        return;
    }
    let o = Ovol::open(&root).expect("the installed OVol");
    let (mut cars, mut courses) = (BTreeSet::new(), BTreeSet::new());
    for e in &got.events {
        cars.extend(e.rewards.prizes.iter().map(|p| p.car.clone()));
        cars.extend(texts(&e.rules, "cars"));
        for r in &e.races {
            cars.extend(r.opponents.iter().cloned());
            cars.extend(texts(&r.params, "car"));
            courses.extend(r.course.iter().chain(&r.courses).cloned());
        }
    }
    let rewards = got
        .awards
        .iter()
        .map(|a| &a.rewards)
        .chain(got.licenses.iter().map(|l| &l.rewards));
    cars.extend(rewards.flat_map(|r| r.prizes.iter().map(|p| p.car.clone())));
    let price = |id: &str| match o.read_record::<Car>(&key(id, Kind::Car)) {
        Some(Ok(c)) => c.description.price.map_or("none".into(), |p| p.to_string()),
        _ => "missing".into(),
    };
    let no_car: Vec<&String> = cars
        .iter()
        .filter(|c| o.read_record::<Car>(&key(c, Kind::Car)).is_none())
        .collect();
    let no_course: Vec<&String> = courses
        .iter()
        .filter(|c| o.read_record::<Course>(&key(c, Kind::Course)).is_none())
        .collect();
    println!(
        "{} cars named, not installed: {no_car:?}; {} courses, not installed: {no_course:?}",
        cars.len(),
        courses.len()
    );
    assert!(no_car.is_empty() && no_course.is_empty());
    if let Some(d) = std::env::var_os("EVENTS_OUT").map(PathBuf::from) {
        let s: String = got.events.iter().map(|e| line(e, &price)).collect();
        std::fs::write(d.join("gt3-events.tsv"), s).expect("events file");
    }
}
