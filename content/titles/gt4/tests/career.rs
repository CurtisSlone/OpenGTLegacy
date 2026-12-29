//! GT4's events as the generic career records (`title_gt4::career`), from the player's disc:
//! the counts, checks against things known apart from the mapping (the permitted-car lists' labels, the missions'
//! own texts, the prize lists), the codec round trip, and every car and course ID looked up in an installed OVol.
//!
//! `cargo test -p title-gt4 --test career -- --ignored --nocapture`. `GT4_DISC` (the NTSC-U image), `GT4_INSTALLED`
//! (the OVol root, default `~/.cache/gt-legacy/ovol/gt4`; skipped with a note when absent). `EVENTS_OUT`: a folder
//! for `gt4-events.tsv`, the numbers the doc is written from (game data: never in git).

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
use title_gt4::career::{CareerTables, WORLD, career_records, event_id, license_id};
use title_gt4::vol::Gt4Disc;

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
#[ignore = "needs a GT4 disc image"]
fn events_from_the_disc() {
    let Some(path) = std::env::var_os("GT4_DISC").map(PathBuf::from).filter(|p| p.is_file()) else {
        eprintln!("SKIP: GT4_DISC does not name a GT4 disc image");
        return;
    };
    let img = Image::open(&path).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4.VOL");
    let t = CareerTables::read(&gt4).expect("the tables");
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
    let filled = t.pools.values().filter(|p| !p.is_empty()).count();
    println!(
        "RACE rows {}, with opponents or a car of their own {filled}",
        t.races.len()
    );
    println!("events by kind (events, races): {kinds:?}");
    println!("by group: {groups:?}");
    println!("entry rules: {rules:?}");
    println!("awards {}, licenses {}", got.awards.len(), got.licenses.len());
    let (mut tuned, mut output, mut entries) = (0, 0, 0);
    for p in t.pools.values().flatten() {
        entries += 1;
        tuned += usize::from(p.tuned);
        output += usize::from(p.output_permille != 1000);
    }
    println!("pool entries {entries}: {tuned} with parts of their own, {output} with an engine output of their own");
    let mut sizes: BTreeMap<u8, usize> = BTreeMap::new();
    t.races.values().for_each(|r| *sizes.entry(r.cars).or_default() += 1);
    println!("rows by cars on the grid: {sizes:?}");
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
    // a prize no event took
    let placed: usize = got.events.iter().map(|e| e.rewards.prizes.len()).sum::<usize>()
        + got.awards.iter().map(|a| a.rewards.prizes.len()).sum::<usize>()
        + got.licenses.iter().map(|l| l.rewards.prizes.len()).sum::<usize>();
    println!(
        "prize rows {} (papers included), prize cars placed {placed}",
        t.presents.len()
    );

    let kind = |k: &str| kinds.get(k).copied().unwrap_or_default();
    assert_eq!(kind("Series"), (33, 197));
    assert_eq!(kind("Endurance"), (16, 16));
    assert_eq!(kind("LicenseTest"), (80, 80));
    assert_eq!(kind("MachineTest"), (4, 4));
    assert_eq!(kind("Challenge"), (39, 39), "34 missions and 5 coffee breaks");
    assert_eq!(got.licenses.len(), 5);
    assert!(sizes.keys().all(|&n| n <= 6), "no grid above six cars");
    assert!(
        got.events
            .iter()
            .all(|e| matches!(e.kind, EventKind::MachineTest) || !e.names.is_empty()),
        "every listed event is named"
    );

    // known apart from the mapping
    let ev = |code: &str| {
        got.events
            .iter()
            .find(|e| e.id == event_id(code))
            .unwrap_or_else(|| panic!("{code}"))
    };
    let sunday = ev("am_sunday_0001");
    assert!(
        sunday.names.iter().any(|n| n.1.contains("Sunday Cup")),
        "{:?}",
        sunday.names
    );
    // each permitted-car list is labeled with the event that names it; another event may use it too
    let (mut own, mut shared) = (0, BTreeSet::new());
    for r in t.races.values() {
        let Some(a) = r.allowed else { continue };
        let label = t.allowed[&a].0.trim_start_matches("reg_");
        let same = label.bytes().zip(r.label.bytes()).take_while(|(x, y)| x == y).count();
        if same + 2 >= label.len().min(r.label.len()) {
            own += 1;
        } else {
            shared.insert(format!("{} -> {label}", r.label));
        }
    }
    println!("rows whose permitted-car list is labeled for their own event: {own}; for another: {shared:?}");
    assert_eq!((own, shared.len()), (244, 12));
    // the missions' texts give the head start in seconds that the row holds
    let hold = |m: &str| t.races[m].hold_s.iter().copied().max();
    assert_eq!((hold("usl0m0026"), hold("usl0m0028")), (Some(90), Some(37)));
    let day: Vec<&str> = got
        .events
        .iter()
        .filter(|e| int(&e.races[0].params, "time_limit_min") == Some(1440))
        .map(|e| e.id.as_str())
        .collect();
    println!("24 hour races: {day:?}");
    assert!(day.iter().any(|d| d.contains("nur")) && day.iter().any(|d| d.contains("sarthe") || d.contains("lemans")));
    println!("the world championship needs {} events", ev(WORLD).requires.len());

    // every reference inside the records
    let events: BTreeSet<&str> = got.events.iter().map(|e| e.id.as_str()).collect();
    let licenses: BTreeSet<String> = ["B", "A", "IB", "IA", "S"].iter().map(|l| license_id(l)).collect();
    for e in &got.events {
        assert!(e.requires.iter().all(|r| events.contains(r.as_str())), "{}", e.id);
        assert!(e.license.iter().all(|l| licenses.contains(l)), "{}", e.id);
    }
    for a in &got.awards {
        assert!(
            texts(&a.condition, "events")
                .iter()
                .all(|r| events.contains(r.as_str())),
            "{}",
            a.id
        );
    }

    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let root = var("GT4_INSTALLED", home.join(".cache/gt-legacy/ovol/gt4"));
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
        std::fs::write(d.join("gt4-events.tsv"), s).expect("events file");
    }
}
