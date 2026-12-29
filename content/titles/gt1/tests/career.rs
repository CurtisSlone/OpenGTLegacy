//! GT1's events as the generic career records (`title_gt1::career`), from the player's disc:
//! the counts, the codec round trip, and every car and course ID looked up in an installed OVol.
//!
//! `cargo test -p title-gt1 --test career -- --ignored --nocapture`. `GT1_IMAGE` (the USA v1.1 image),
//! `GT1_INSTALLED` (the OVol root, default `~/.cache/gt-legacy/ovol/gt1`; skipped with a note when absent).
//! `EVENTS_OUT`: a folder for `gt1-events.tsv`, the numbers the doc is written from (game data: never in git).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ovol::format::codec::{decode_record, encode_record};
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::Course;
use ovol::models::records::event::{Event, EventKind, Param};
use ovol::models::records::value::Value;
use title_gt1::career::{CareerTables, career_records, event_id};
use title_gt1::disc::Gt1Disc;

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

#[test]
#[ignore = "needs a GT1 disc image"]
fn events_from_the_disc() {
    let Some(path) = std::env::var_os("GT1_IMAGE").map(PathBuf::from).filter(|p| p.is_file()) else {
        eprintln!("SKIP: GT1_IMAGE does not name a GT1 disc image");
        return;
    };
    let img = Image::open(&path).expect("disc image");
    let gt1 = Gt1Disc::open(&img).expect("the GT1 disc");
    let t = CareerTables::read(&gt1).expect("the tables");
    let got = career_records(&t).expect("the records");

    let mut kinds: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for e in &got.events {
        let b = encode_record(e).expect("encode");
        assert_eq!(&decode_record::<Event>(&b, "event").expect("decode"), e);
        let k = kinds.entry(format!("{:?}", e.kind)).or_default();
        *k = (k.0 + 1, k.1 + e.races.len());
    }
    println!("events by kind (events, races): {kinds:?}");
    let kind = |k: &str| kinds.get(k).copied().unwrap_or_default();
    assert_eq!(kind("Series"), (14, 56));
    assert_eq!(kind("Race"), (5, 5));
    assert_eq!(kind("Endurance"), (4, 4));
    assert_eq!(kind("LicenseTest"), (24, 24));

    // the first cup's prize money, and the licenses the menu asks for
    let first = &got.events[0];
    assert_eq!(first.rewards.credits_by_place, [3000, 1000, 500, 400, 300, 200]);
    let mut asked: BTreeMap<&str, usize> = BTreeMap::new();
    for e in got.events.iter().filter(|e| !matches!(e.kind, EventKind::LicenseTest)) {
        *asked.entry(e.license.as_deref().unwrap_or("none")).or_default() += 1;
    }
    println!("events by license: {asked:?}");
    assert_eq!(
        asked,
        [
            ("gt1-license-a", 7),
            ("gt1-license-b", 5),
            ("gt1-license-ia", 6),
            ("none", 5)
        ]
        .into_iter()
        .collect()
    );
    assert_eq!(got.events[3].requires, [event_id(0), event_id(1), event_id(2)]);

    // each event's name against its own races: the pages print the number of races, the license and the cars taken
    for e in &got.events[..22] {
        let course = e.races.iter().filter_map(|r| r.course.as_deref()).collect::<Vec<_>>().join(" ");
        let rules: Vec<String> = e
            .rules
            .iter()
            .map(|r| match &r.value {
                Value::List(l) if l.len() > 3 => format!("{} of {}", r.name, l.len()),
                v => format!("{} {v:?}", r.name),
            })
            .collect();
        println!("{}: {:?}: {} races, {}: {course}", e.id, e.names[0].1, e.races.len(), rules.join(", "));
    }
    let races: Vec<usize> = got.events[..22].iter().map(|e| e.races.len()).collect();
    assert_eq!(races, [3, 3, 4, 6, 5, 5, 3, 3, 3, 3, 1, 1, 1, 1, 1, 3, 5, 5, 5, 1, 1, 1]);
    let t = |k: usize, name: &str| texts(&got.events[k].rules, name);
    assert_eq!([7, 8, 9].map(|k| t(k, "drivetrain").join("")), ["FF", "FR", "4WD"]);
    assert_eq!([16, 17, 18].map(|k| t(k, "countries").join(" ")), ["JP US", "JP GB", "US GB"]);
    assert_eq!([4, 5, 21].map(|k| t(k, "tuning").join("")), ["none", "no_racing_modification", "no_racing_modification"]);
    assert_eq!([4, 5, 21].map(|k| t(k, "car_kind").join("")), ["road"; 3]);
    assert_eq!(t(6, "cars").len(), 68);
    for k in [0, 1, 2, 10, 11, 12, 13, 14, 15, 19, 20] {
        assert!(got.events[k].rules.is_empty(), "{}", got.events[k].id);
    }

    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let root = var("GT1_INSTALLED", home.join(".cache/gt-legacy/ovol/gt1"));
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
        std::fs::write(d.join("gt1-events.tsv"), s).expect("events file");
    }
}
