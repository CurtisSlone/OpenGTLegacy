//! The career rules over the records the installers wrote (`career.ovf`), for every title installed: no rule this
//! crate does not know, a car that fits every rule enters every event, the licenses open on GT2's ladder, what is
//! paid, the points, and the awards.
//!
//! `cargo test -p career --test titles -- --ignored --nocapture`. `GT1_INSTALLED` to `GT4_INSTALLED`: the OVol roots
//! (default `~/.cache/gt-legacy/ovol/gt<n>`); `-` leaves a title out (GT2, whose licenses open the events, is needed).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use career::award;
use career::entry::{Entrant, Progress, Refusal, TireClass, gate, may_enter, power_limit, unknown_rules};
use career::payout::{Finish, Rules, payout, pick, place_points};
use career::{param, param_int, param_text};
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::Record;
use ovol::models::records::event::{Award, Event, EventKind, License};
use ovol::models::records::value::Value;

fn root(n: u32) -> PathBuf {
    std::env::var_os(format!("GT{n}_INSTALLED")).map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(format!(".cache/gt-legacy/ovol/gt{n}"))
    })
}

/// Every record of `T`'s kind in an OVol.
fn all<T: Record>(o: &Ovol, title: &str) -> Vec<T> {
    let mut out = Vec::new();
    for (_, v) in &o.volumes {
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            if Kind::from_tag(r.kind) == Some(T::KIND) {
                out.push(v.read_record_row(&r).unwrap_or_else(|e| panic!("{title}: {e:?}")));
            }
        }
    }
    out
}

struct Career<'a> {
    won: &'a [String],
    held: BTreeSet<&'a str>,
}

impl Progress for Career<'_> {
    fn best_place(&self, event: &str) -> Option<u32> {
        self.won.iter().any(|e| e == event).then_some(1)
    }
    fn holds(&self, license: &str) -> bool {
        self.held.contains(license)
    }
}

fn first<'a>(e: &'a Event, rule: &str) -> Option<&'a str> {
    match param(&e.rules, rule)? {
        Value::List(l) => match l.first()? {
            Value::Text(t) => Some(t),
            _ => None,
        },
        _ => None,
    }
}

/// A car made to fit the event's rules.
fn fitting(e: &Event) -> Entrant<'_> {
    let int = |n: &str| param_int(&e.rules, n);
    let limit = |n: &str| power_limit(e, n).ok().flatten();
    let text = |n: &str| param_text(&e.rules, n);
    let tuning = text("tuning");
    Entrant {
        car: first(e, "cars").unwrap_or("any"),
        drivetrain: text("drivetrain").unwrap_or("FR"),
        power: limit("power_min").or(limit("power_max")).unwrap_or(100),
        turbo: text("aspiration") == Some("turbo"),
        supercharger: text("aspiration") == Some("supercharger"),
        racing_modification: tuning == Some("racing_modification"),
        tuning_parts: tuning == Some("tuned"),
        tires: &["dirt", "snow"],
        weight_kg: int("weight_max_kg").or(Some(1200)),
        length_mm: int("length_max_mm").or(Some(4400)),
        year: int("year_min").or(int("year_max")).or(Some(1998)),
        country: first(e, "countries").or(Some("JP")),
        kind: Some(text("car_kind").unwrap_or(if tuning == Some("racing_car") { "race" } else { "road" })),
        open: Some(true),
        tire_class: Some(TireClass::Normal),
        ..Entrant::default()
    }
}

#[test]
#[ignore = "needs the four titles' OVol installs"]
fn the_rules_read_every_title() {
    let mut licenses: Vec<License> = Vec::new();
    let mut titles: Vec<(u32, Vec<Event>, Vec<Award>)> = Vec::new();
    for n in 1..=4 {
        let name = format!("gt{n}");
        if root(n).as_os_str() == "-" {
            println!("GT{n}: LEFT OUT");
            continue;
        }
        let o = Ovol::open(&root(n)).expect("the OVol");
        let (events, awards): (Vec<Event>, Vec<Award>) = (all(&o, &name), all(&o, &name));
        assert!(!events.is_empty(), "{name}: no events installed: {}", root(n).display());
        licenses.extend(all::<License>(&o, &name));
        titles.push((n, events, awards));
    }
    let ladder: Vec<&License> = licenses.iter().filter(|l| l.id.starts_with("gt2-")).collect();
    let mut cut = BTreeMap::new();
    for (n, events, awards) in &titles {
        let ids: BTreeSet<&str> = events.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids.len(), events.len());
        let mut asks: BTreeMap<String, usize> = BTreeMap::new();
        for e in events {
            assert!(unknown_rules(e).is_empty(), "{}: {:?}", e.id, unknown_rules(e));
            for id in &e.requires {
                assert!(ids.contains(id.as_str()), "{} needs {id}", e.id);
            }
            let car = fitting(e);
            let mut own = Career {
                won: &e.requires,
                held: BTreeSet::new(),
            };
            let without = may_enter(e, &licenses, Some(&car), &own);
            match e.license.as_deref() {
                None => assert_eq!(without, Ok(()), "{}: {:?}", e.id, e.rules),
                Some(l) => {
                    let of = licenses.iter().find(|x| x.id == l).expect("its license is installed");
                    let g = gate(l, &licenses).expect("GT2 is installed");
                    let opens = ladder.iter().find(|x| x.id == g).expect("on GT2's ladder");
                    let level = if of.level == "R" { "A" } else { of.level.as_str() };
                    assert_eq!(opens.level, level, "{}", e.id);
                    assert_eq!(without, Err(Refusal::License(g.into())), "{}", e.id);
                    *asks.entry(format!("{} by {}", of.level, opens.level)).or_default() += 1;
                    own.held.insert(g);
                    assert_eq!(may_enter(e, &licenses, Some(&car), &own), Ok(()), "{}: {:?}", e.id, e.rules);
                }
            }
            // a car nothing is known of stays out of every event that asks for one of its facts, and only those
            let blank = Entrant {
                weight_kg: None,
                length_mm: None,
                year: None,
                country: None,
                kind: None,
                open: None,
                tire_class: None,
                ..car.clone()
            };
            let facts = ["weight_max_kg", "length_max_mm", "year_min", "year_max", "countries", "car_kind", "tires_max"];
            let asks_fact = e.rules.iter().any(|r| facts.contains(&r.name.as_str()))
                || matches!(param_text(&e.rules, "tuning"), Some("racing_car" | "tuned" | "normal"));
            let r = may_enter(e, &licenses, Some(&blank), &own);
            assert_eq!(matches!(r, Err(Refusal::NotKnown(_))), asks_fact, "{}: {r:?} {:?}", e.id, e.rules);

            let mut best = 0;
            for p in 1..=6 {
                let finish = |n| if e.kind == EventKind::Series { Finish::Round { place: n } } else { Finish::Race { place: n } };
                let (full, paid) = (payout(e, finish(p), &Rules::GT2), payout(e, finish(p), &Rules::OURS));
                assert_eq!(paid.credits, full.credits.min(500_000));
                best = best.max(full.credits);
            }
            if e.kind == EventKind::Series {
                best = best.max(payout(e, Finish::Series { standing: 1 }, &Rules::GT2).credits);
                let points: Vec<u32> = (1..=6).map(|p| place_points(&e.rewards, p)).collect();
                let want = if *n >= 3 { [10, 6, 4, 3, 2, 1] } else { [8, 6, 4, 3, 2, 1] };
                assert_eq!(points, want, "{}", e.id);
            }
            if best > 500_000 {
                cut.insert(e.id.as_str(), best);
            }
        }
        let (mut sets, mut shares) = (0, 0);
        for a in awards {
            match award::events(a) {
                Ok(of) => {
                    sets += 1;
                    assert!(!of.is_empty() && of.iter().all(|e| ids.contains(e)), "{}", a.id);
                    let due = award::due(a, &|_| 1, &[]).expect("a set");
                    assert!(!pick(&due, 5).expect("its picks").is_empty(), "{} gives nothing", a.id);
                }
                Err(award::Bad::Share) => shares += 1,
                Err(e) => panic!("{}: {e:?}", a.id),
            }
        }
        println!("GT{n}: {} events, licenses asked {asks:?}, {sets} set awards, {shares} by share", events.len());
    }
    println!("payments the limit cuts: {cut:?}");
    assert_eq!(cut.len(), if titles.iter().any(|t| t.0 == 4) { 5 } else { 0 });
    assert!(cut.keys().all(|e| e.starts_with("gt4-")));
}
