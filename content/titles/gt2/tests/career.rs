//! The A5 mapping's gate: GT2's events and licenses as the generic `Event` and
//! `License` records (`title_gt2::career`), read back against the earlier port's tables on the same disc. The earlier
//! port's side is `tools/legacy-ref career` (`career.tsv`: its `event`, `test`, `pays`, `gold`, `order` and table
//! lines).
//!
//! Checked for every GT Mode event record (248): the record maps (to an event, a series' round or a license's
//! prize), and the prize money by place, the championship bonus, the prize cars, the license, drivetrain, power
//! limit, car kind, modification rule, dirt tires and eligible cars read back from the generic record equal
//! the earlier port's for the record GT2 pays and checks (its own; race 01's for a championship round), with its own
//! course and laps. For every license test (60): its license, number, car and course; each license's all-gold car.
//! The unlock lists, the points table and the random course list equal the earlier port's tables. Every generic record
//! survives the codec. With an installed GT2 OVol, the mapping's input is the installed `gt2-classic-event-rules`
//! record (asserted equal to the disc's), and every car and course ID the records name is looked up.
//!
//! `cargo test -p title-gt2 --test career -- --ignored --nocapture`. `GT2_DISC` (the disc image),
//! `GT2_CAREER_REF` (legacy-ref's output folder, default `~/.cache/gt-legacy/prizes/legacy-ref`), `GT2_INSTALLED`
//! (an installed OVol root, default `~/.cache/gt-legacy/ovol/gt2`; skipped with a note when absent).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ovol::format::codec::{decode_record, encode_record};
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::Course;
use ovol::models::records::event::{Event, EventKind, License, Param};
use ovol::models::records::gt2_classic::{EVENT_RULES_ID, Gt2Classic};
use ovol::models::records::origin::Origin;
use ovol::models::records::value::Value;
use title_gt2::career::{self, CREDIT_SCALE, DRIVETRAINS, LICENSES, car_id, event_id, license_id};
use title_gt2::classic;
use title_gt2::vol::Gt2Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn var(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(default))
}

fn list(s: &str) -> Vec<&str> {
    if s == "-" { Vec::new() } else { s.split(',').collect() }
}

fn param<'a>(p: &'a [Param], name: &str) -> Option<&'a Value> {
    p.iter().find(|x| x.name == name).map(|x| &x.value)
}

fn text<'a>(p: &'a [Param], name: &str) -> Option<&'a str> {
    match param(p, name) {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

fn int(p: &[Param], name: &str) -> Option<i64> {
    match param(p, name) {
        Some(Value::Int(v)) => Some(*v),
        _ => None,
    }
}

/// An event's entry facts read back from the generic record, in the earlier port's `event` line form: license level,
/// drivetrain, power limit, car kind, modification, rally, the eligible cars.
fn entry_facts(e: &Event) -> (u8, u8, i64, u8, u8, u8, Vec<String>) {
    let license = e.license.as_ref().map_or(0, |l| {
        LICENSES
            .iter()
            .position(|x| license_id(x.0) == *l)
            .expect("a GT2 license") as u8
            + 1
    });
    let drivetrain = text(&e.rules, "drivetrain").map_or(0, |d| {
        DRIVETRAINS.iter().position(|x| *x == d).expect("a drivetrain label") as u8 + 1
    });
    let power = int(&e.rules, "power_max").unwrap_or(0);
    if power != 0 {
        assert_eq!(text(&e.rules, "power_unit"), Some("ps"), "{}", e.id);
    }
    let kind = match text(&e.rules, "aspiration") {
        None => 0,
        Some("na") => 1,
        Some("turbo") => 2,
        Some(x) => panic!("{}: aspiration {x}", e.id),
    };
    let modification = match text(&e.rules, "tuning") {
        None => 0,
        Some("no_racing_modification") => 1,
        Some("racing_modification") => 2,
        Some("none") => 3,
        Some(x) => panic!("{}: tuning {x}", e.id),
    };
    let rally = match text(&e.rules, "tires") {
        None => 0,
        Some("dirt") => 1,
        Some(x) => panic!("{}: tires {x}", e.id),
    };
    let cars = match param(&e.rules, "cars") {
        None => Vec::new(),
        Some(Value::List(v)) => v
            .iter()
            .map(|c| match c {
                Value::Text(t) => t.clone(),
                _ => panic!("{}: a car that is not text", e.id),
            })
            .collect(),
        Some(_) => panic!("{}: cars is not a list", e.id),
    };
    (license, drivetrain, power, kind, modification, rally, cars)
}

/// The first name of a names list.
fn name(n: &[(String, String)]) -> &str {
    n.first().map_or("", |x| x.1.as_str())
}

/// The events' and licenses' numbers, as two local files (game data: never in git): `events.tsv`
/// (each generic event: ID, kind, group, license, rounds, laps of the first, credits by place, bonus, entry rule
/// names, prize cars with name and price) and `cars.tsv` (every installed GT2 car: ID, maker, name, year, price).
fn report(o: &Ovol, disc: &Gt2Disc, records: &career::CareerRecords, out: &std::path::Path) {
    let car = |id: &str| o.read_record::<Car>(&key(id, Kind::Car)).and_then(Result::ok);
    let mut s = String::new();
    for e in &records.events {
        let scale = int(&e.rewards.params, "scale").unwrap_or(1);
        let prizes: Vec<String> = e
            .rewards
            .prizes
            .iter()
            .map(|p| match car(&p.car) {
                Some(c) => format!("{} [{} | {}]", p.car, name(&c.description.names), c.description.price.unwrap_or(0)),
                None => p.car.clone(),
            })
            .collect();
        s += &format!(
            "{}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            e.id,
            e.kind,
            e.group.as_deref().unwrap_or(""),
            e.license.as_deref().unwrap_or("-"),
            e.races.len(),
            e.races[0].laps.map_or("-".to_string(), |l| l.to_string()),
            e.rewards.credits_by_place.iter().map(|&c| (i64::from(c) * scale).to_string()).collect::<Vec<_>>().join(","),
            i64::from(e.rewards.bonus.unwrap_or(0)) * scale,
            e.rules.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(","),
            prizes.join("; "),
        );
    }
    for l in &records.licenses {
        let p = l.rewards.prizes.first().and_then(|p| car(&p.car).map(|c| (p.car.clone(), c)));
        s += &format!(
            "{}\tLicense\t{}\t-\t10\t-\t\t0\t\t{}\n",
            l.id,
            l.level,
            p.map_or(String::new(), |(id, c)| format!("{id} [{} | {}]", name(&c.description.names), c.description.price.unwrap_or(0)))
        );
    }
    std::fs::create_dir_all(out).expect("the report folder");
    std::fs::write(out.join("events.tsv"), s).expect("events.tsv");
    let mut s = String::new();
    for code in title_gt2::draw::car::codes(disc) {
        let id = format!("gt2-{}", code.to_ascii_lowercase());
        if let Some(c) = car(&id) {
            let d = &c.description;
            s += &format!(
                "{id}\t{}\t{}\t{}\t{}\t{:?}\n",
                d.maker.as_deref().unwrap_or(""),
                name(&d.names),
                d.year.map_or(String::new(), |y| y.to_string()),
                d.price.map_or(String::new(), |p| p.to_string()),
                d.kind
            );
        }
    }
    std::fs::write(out.join("cars.tsv"), s).expect("cars.tsv");
    println!("report: {}", out.display());
}

fn key(id: &str, kind: Kind) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

#[test]
#[ignore = "needs a GT2 disc image and legacy-ref's career.tsv"]
fn career_records_equal_legacy() {
    let tsv = std::fs::read_to_string(var("GT2_CAREER_REF", ".cache/gt-legacy/prizes/legacy-ref").join("career.tsv"))
        .expect("legacy-ref's career.tsv (tools/legacy-ref/build.sh career <data> <out>)");
    let disc_path = std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image");
    let img = Image::open(&disc_path).expect("disc image");
    let disc = Gt2Disc::open(&img).expect("GT2.VOL");
    let (mut classic, _) = classic::events_record(&disc).expect("the event records");
    let (tables, _) = career::career_tables(&disc).expect("the career tables");

    // the installed record is the mapping's input when there is one
    let installed = var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2");
    let ovol = installed.is_dir().then(|| Ovol::open(&installed).expect("the installed OVol"));
    match &ovol {
        Some(o) => {
            let rec = o
                .read_record::<Gt2Classic>(&key(EVENT_RULES_ID, Kind::Gt2Classic))
                .expect("the installed gt2-classic-event-rules record")
                .expect("it decodes");
            assert!(rec.events == classic.events, "the installed event records differ from the disc's");
            assert!(rec.opponents == classic.opponents, "the installed opponent lists differ from the disc's");
            classic = rec;
            println!("input: the installed {EVENT_RULES_ID} record of {} (equal to the disc's)", installed.display());
        }
        None => println!("input: the disc's event records (no installed OVol at {})", installed.display()),
    }
    let records = career::career_records(&classic, &tables).expect("the mapping");

    // an install with the career records (item version 15) holds these, Arcade's left out, each with its origin
    if let Some(o) = &ovol {
        let want = career::installed(&classic, &tables).expect("the records to install");
        assert_eq!((want.events.len(), want.licenses.len()), (286, 6));
        let have = |id: &str, k: Kind| o.read_record::<Event>(&key(id, k)).map(|r| r.expect("it decodes"));
        match have(&want.events[0].id, Kind::Event) {
            None => println!("the install has no career records (from before GT2 item version 15)"),
            Some(_) => {
                for e in &want.events {
                    assert!(have(&e.id, Kind::Event).as_ref() == Some(e), "{}: the installed event differs", e.id);
                    assert!(o.read_record::<Origin>(&key(&e.id, Kind::Origin)).is_some(), "{}: no origin", e.id);
                }
                for l in &want.licenses {
                    let r = o.read_record::<License>(&key(&l.id, Kind::License)).expect("installed").expect("decodes");
                    assert!(r == *l, "{}: the installed license differs", l.id);
                }
                println!("the installed career records: {} events, {} licenses, equal", want.events.len(), want.licenses.len());
            }
        }
    }

    // the earlier port's lines
    let mut events: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let (mut pays, mut order, mut tests, mut gold) = (BTreeMap::new(), Vec::new(), Vec::new(), BTreeMap::new());
    for line in tsv.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let what = f[0];
        match what {
            "points" => assert_eq!(list(f[1]), tables.points.iter().map(|p| p.to_string()).collect::<Vec<_>>()),
            "random" => {
                assert_eq!(f[1], tables.random_course_name);
                assert_eq!(list(f[2]), tables.random_courses);
            }
            "unlock" if f[1] == "pro" => {
                assert_eq!(list(f[2]), tables.pro_league_prefixes);
                assert_eq!(list(f[3]), tables.pro_league_needs);
            }
            "unlock" => {
                assert_eq!(f[2], tables.world_cup_prefix);
                assert_eq!(list(f[3]), tables.world_cup_needs);
            }
            "machine" => assert_eq!(list(f[1]), tables.machine_tests),
            "free" => assert_eq!(list(f[1]), tables.free_race_prefixes),
            "order" => order.push(f[2]),
            "event" => {
                events.insert(f[1], f);
            }
            "pays" => {
                pays.insert(f[1], f[2]);
            }
            "test" => tests.push(f),
            "gold" => {
                gold.insert(f[1], f[2]);
            }
            _ => {}
        }
    }
    assert_eq!(events.len(), 248, "legacy's GT Mode event records");
    assert_eq!(tests.len(), 60, "legacy's license tests");

    // every generic record survives the codec
    for e in &records.events {
        let b = encode_record(e).expect("encodes");
        assert!(decode_record::<Event>(&b, "event").expect("decodes") == *e, "{}: codec round trip", e.id);
    }
    for l in &records.licenses {
        let b = encode_record(l).expect("encodes");
        assert!(decode_record::<License>(&b, "license").expect("decodes") == *l, "{}: codec round trip", l.id);
    }
    assert!(records.awards.is_empty(), "GT2 has no completion award");

    // native ID -> (event, round)
    let mut by_native: BTreeMap<&str, (&Event, usize)> = BTreeMap::new();
    for e in records.events.iter().filter(|e| text(&e.params, "source") == Some("gt_mode")) {
        for (k, r) in e.races.iter().enumerate() {
            let id = text(&r.params, "native_id").expect("a race's native ID");
            assert!(by_native.insert(id, (e, k)).is_none(), "{id}: mapped twice");
        }
    }
    // GT2's event order is the generic events' order (a series sits at its first round)
    let mapped: Vec<&str> = order.iter().copied().filter(|id| by_native.contains_key(id)).collect();
    let ours: Vec<&str> = {
        let mut v: Vec<&Event> = by_native.values().map(|x| x.0).collect();
        v.sort_by_key(|e| e.order);
        v.dedup_by_key(|e| e.order);
        v.iter()
            .flat_map(|e| e.races.iter().map(|r| text(&r.params, "native_id").unwrap()))
            .collect()
    };
    assert_eq!(ours, mapped, "the events' order against GT2's event index");

    let (mut singles, mut rounds, mut prize_records, mut with_cars, mut round_differs) = (0, 0, 0, 0, Vec::new());
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for (id, f) in &events {
        let paid = events[pays[id]].clone();
        if let Some(level) = LICENSES.iter().position(|l| *id == format!("{}00", l.1)) {
            // a license's prize record: only its first prize car is a fact
            prize_records += 1;
            let l = &records.licenses[level];
            let cars: Vec<String> = list(f[4]).iter().map(|c| car_id(c.parse().unwrap())).collect();
            let got: Vec<&str> = l.rewards.prizes.iter().map(|p| p.car.as_str()).collect();
            assert_eq!(got, cars.iter().take(1).map(String::as_str).collect::<Vec<_>>(), "{id}: the all-gold car");
            assert!(l.rewards.prizes.iter().all(|p| p.condition == "all_gold" && p.pick == "all"), "{id}");
            assert!(list(f[2]).iter().all(|p| *p == "0") && f[3] == "0", "{id}: a license prize record with money");
            continue;
        }
        let (e, k) = *by_native.get(id).unwrap_or_else(|| panic!("{id}: not mapped"));
        let series = e.kind == EventKind::Series;
        if series {
            rounds += 1;
            assert_eq!(f[14], format!("{},{},{}", text(&e.params, "native_id").unwrap(), e.races.len(), k + 1), "{id}");
            if k > 0 && f[2..12] != events[pays[id]][2..12] {
                round_differs.push(*id);
            }
        } else {
            singles += 1;
            assert_eq!((f[14], k, e.races.len()), ("-", 0, 1), "{id}");
            assert_eq!(e.id, event_id(id));
        }
        *kinds.entry(format!("{:?}", e.kind)).or_default() += 1;
        // money
        let scale = int(&e.rewards.params, "scale").expect("a scale");
        assert_eq!(scale, CREDIT_SCALE);
        let credits: Vec<String> = e.rewards.credits_by_place.iter().map(|&c| (i64::from(c) * scale).to_string()).collect();
        assert_eq!(credits, list(paid[2]), "{id}: prize money by place");
        assert_eq!(
            (i64::from(e.rewards.bonus.unwrap_or(0)) * scale).to_string(),
            paid[3],
            "{id}: the championship bonus"
        );
        if series {
            assert_eq!(e.rewards.points_by_place, tables.points, "{id}: points");
        } else {
            assert!(e.rewards.points_by_place.is_empty() && e.rewards.bonus.is_none(), "{id}");
        }
        // prize cars
        let cars: Vec<String> = list(paid[4]).iter().map(|c| car_id(c.parse().unwrap())).collect();
        let got: Vec<&str> = e.rewards.prizes.iter().map(|p| p.car.as_str()).collect();
        assert_eq!(got, cars, "{id}: prize cars");
        let condition = if series { "series_win" } else { "win" };
        assert!(
            e.rewards.prizes.iter().all(|p| p.condition == condition && p.pick == "random_one"),
            "{id}: prize conditions"
        );
        with_cars += usize::from(!cars.is_empty() && k == 0);
        // entry rules
        let (license, drivetrain, power, kind, modification, rally, eligible) = entry_facts(e);
        let want: Vec<String> = list(paid[11]).iter().map(|c| car_id(c.parse().unwrap())).collect();
        assert_eq!(
            (
                license.to_string().as_str(),
                drivetrain.to_string().as_str(),
                power.to_string().as_str(),
                kind.to_string().as_str(),
                modification.to_string().as_str(),
                rally.to_string().as_str()
            ),
            (paid[5], paid[6], paid[7], paid[8], paid[9], paid[10]),
            "{id}: license, drivetrain, power, car kind, modification, rally"
        );
        assert_eq!(eligible, want, "{id}: eligible cars");
        // unlocks
        let needs = |prefixes: &[String], needs: &[String]| {
            prefixes.iter().any(|p| id.starts_with(p.as_str())).then(|| needs.iter().map(|n| event_id(n)).collect::<Vec<_>>())
        };
        let want = needs(&tables.pro_league_prefixes, &tables.pro_league_needs)
            .or_else(|| needs(std::slice::from_ref(&tables.world_cup_prefix), &tables.world_cup_needs))
            .unwrap_or_default();
        assert_eq!(e.requires, want, "{id}: unlocks");
        assert_eq!(int(&e.rules, "requires_place"), (!want.is_empty()).then_some(1), "{id}");
        // its own course and laps
        let r = &e.races[k];
        if f[12] == tables.random_course_name {
            assert!(r.course.is_none(), "{id}");
            let want: Vec<String> = tables.random_courses.iter().map(|c| title_gt2::course::id(c)).collect();
            assert_eq!(r.courses, want, "{id}: the random course list");
        } else {
            assert_eq!(r.course.as_deref(), Some(title_gt2::course::id(f[12]).as_str()), "{id}: course");
            assert!(r.courses.is_empty(), "{id}");
        }
        let laps: u32 = f[13].parse().expect("laps");
        assert_eq!(r.laps, (laps != 255).then_some(laps), "{id}: laps");
    }

    // the licenses and their tests
    for (level, l) in records.licenses.iter().enumerate() {
        assert_eq!((l.id.as_str(), l.level.as_str(), l.order), (license_id(LICENSES[level].0).as_str(), LICENSES[level].0, level as u32));
        let want = if level == 0 { Vec::new() } else { vec![license_id(LICENSES[level - 1].0)] };
        assert_eq!(l.requires, want, "{}: what unlocks it", l.id);
        assert_eq!(l.tests.len(), 10, "{}: tests", l.id);
    }
    for f in &tests {
        let (id, record, number, car, course) = (f[1], f[2].parse::<usize>().unwrap(), f[3].parse::<usize>().unwrap(), f[4], f[5]);
        let l = &records.licenses[5 - record];
        assert_eq!(l.tests[number], event_id(id), "{id}: its place in its license");
        let e = records.events.iter().find(|e| e.id == event_id(id)).unwrap_or_else(|| panic!("{id}: not mapped"));
        assert_eq!(e.kind, EventKind::LicenseTest);
        assert_eq!((e.group.as_deref(), e.order as usize), (Some(l.level.as_str()), number), "{id}");
        let r = &e.races[0];
        assert_eq!(text(&r.params, "car"), Some(car_id(car.parse().unwrap()).as_str()), "{id}: car");
        assert_eq!(r.course.as_deref(), Some(title_gt2::course::id(course).as_str()), "{id}: course");
        assert_eq!(r.targets.len(), 4, "{id}: targets");
        // the all-gold car the earlier port's prize state gives for this test
        let got = l.rewards.prizes.first().map_or("-".to_string(), |p| p.car.clone());
        let want = match gold[id] {
            "-" => "-".to_string(),
            c => car_id(c.parse().unwrap()),
        };
        assert_eq!(got, want, "{id}: the all-gold car");
    }

    // the content IDs against an installed OVol
    if let Some(o) = &ovol {
        let mut cars: BTreeMap<String, &'static str> = BTreeMap::new();
        let mut courses = BTreeSet::new();
        for e in &records.events {
            for p in &e.rewards.prizes {
                cars.insert(p.car.clone(), "prize");
            }
            if let Some(Value::List(v)) = param(&e.rules, "cars") {
                for c in v {
                    if let Value::Text(t) = c {
                        cars.entry(t.clone()).or_insert("eligible");
                    }
                }
            }
            for r in &e.races {
                for c in &r.opponents {
                    cars.entry(c.clone()).or_insert("opponent");
                }
                if let Some(c) = text(&r.params, "car") {
                    cars.entry(c.to_string()).or_insert("license test");
                }
                courses.extend(r.course.iter().chain(&r.courses).cloned());
            }
        }
        for l in &records.licenses {
            for p in &l.rewards.prizes {
                cars.insert(p.car.clone(), "prize");
            }
        }
        let mut missing: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, role) in &cars {
            if o.read_record::<Car>(&key(id, Kind::Car)).is_none() {
                missing.entry(*role).or_default().push(id.as_str());
            }
        }
        let no_course: Vec<&String> = courses
            .iter()
            .filter(|id| o.read_record::<Course>(&key(id, Kind::Course)).is_none())
            .collect();
        println!(
            "content IDs: {} cars and {} courses named; cars with no installed Car record: {:?}; courses with no installed Course record: {:?}",
            cars.len(),
            courses.len(),
            missing,
            no_course
        );
        assert!(!missing.contains_key("prize"), "a prize car with no installed Car record");
        if let Some(out) = std::env::var_os("GT2_CAREER_REPORT").map(PathBuf::from) {
            report(o, &disc, &records, &out);
        }
    }

    println!(
        "{} GT Mode records map: {singles} single events, {rounds} championship rounds in {} series, {prize_records} license prize records; {} generic events ({} GT Mode, 60 license tests, {} Arcade), {} licenses, 0 awards",
        events.len(),
        kinds.get("Series").copied().unwrap_or(0) / 5,
        records.events.len(),
        by_native.values().map(|x| &x.0.id).collect::<BTreeSet<_>>().len(),
        records.events.iter().filter(|e| text(&e.params, "source") == Some("arcade")).count(),
        records.licenses.len(),
    );
    println!("GT Mode records by generic kind (a series counts each round): {kinds:?}");
    // names and pages (`eventnames`): every event GT2's pages list has both
    let unnamed: Vec<&str> = records
        .events
        .iter()
        .filter(|e| text(&e.params, "source") == Some("gt_mode") && e.names.is_empty())
        .filter_map(|e| text(&e.params, "native_id"))
        .collect();
    assert_eq!(unnamed, ["FPM0001", "FPS0001"], "events with no name");
    let want: BTreeMap<String, usize> =
        [("Endurance", 7), ("FreeRun", 3), ("MachineTest", 3), ("Race", 182), ("Rally", 27), ("Series", 20)]
            .into_iter()
            .map(|(k, n)| (k.to_string(), n))
            .collect();
    assert_eq!(kinds, want, "GT Mode records by kind");
    println!("events and series with prize cars: {with_cars}; plus 6 licenses with an all-gold car");
    println!(
        "championship rounds whose own prize or entry fields differ from race 01's (GT2 reads race 01's): {round_differs:?}"
    );
}
