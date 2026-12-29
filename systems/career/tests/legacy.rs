//! The career rules against the earlier port's results for every GT2 event. GT2's events are mapped to the
//! generic records (`title_gt2::career`) from the disc. The earlier port's side is `career.tsv`, written by
//! its reference tool with its own rules:
//!
//! * `single` / `round` / `title`: what a result adds to the credits and to the total prize money, under its
//!   classic and remaster rules, for places and standings 1 to 6 of every event record ([`payout`] under
//!   `Rules::GT2` and `Rules::OURS`); a round's points against GT2's table;
//! * `pick`: the prize car a win draws, for 12 seeds per event with prize cars ([`pick`] with one draw of GT2's
//!   classic generator, which this test owns);
//! * `gold`: the car a license's first all-gold gives ([`license_prizes`]);
//! * `cap`: the credit add near GT2's limit; `series`: 300 seeded five-round series' standings; `take`: whether a
//!   license's tests may be taken;
//! * `entry`: 301 entry cases per event record (one that should pass, 300 seeded) with GT2's return code
//!   ([`may_enter`]). A case's power is in PS, as GT2 stores its limits: it is read into whole hp as a limit is.
//!   A championship's later rounds and the six license prize records are skipped: GT2 never enters them (a
//!   round is reached through the series, which checks race 01's rules), and the generic series holds race 01's
//!   rules.
//!
//! The day rule has no function in the earlier port to compare with; its unit test stands alone.
//!
//! `cargo test -p career --test legacy -- --ignored --nocapture`. `GT2_DISC` (the disc image), `GT2_CAREER_REF`
//! (the folder with `career.tsv`, default `~/.cache/gt-legacy/prizes/legacy-ref`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use career::entry::{Entrant, Progress, Refusal, TireClass, may_enter, may_take, unknown_rules};
use career::payout::{Finish, Rules, add_credits, license_prizes, payout, pick, standing_of, standings};
use career::param_text;
use engine_core::units::disc_ps_limit_hp;
use classic_core::rng::ClassicRng;
use title_disc::image::Image;
use ovol::models::records::event::{Event, EventKind};
use title_gt2::career::{CareerRecords, LICENSES, car_id, career_records, career_tables, event_id, license_id};
use title_gt2::vol::Gt2Disc;

fn var(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(default)
    })
}

fn list(s: &str) -> Vec<&str> {
    if s == "-" { Vec::new() } else { s.split(',').collect() }
}

fn num<T: std::str::FromStr>(s: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    s.parse().expect("a number")
}

/// The career of one entry case.
struct Case {
    /// Events won (content IDs).
    won: Vec<String>,
    /// The one license held (GT2's "highest license"), if any.
    license: Option<String>,
}

impl Progress for Case {
    fn best_place(&self, event: &str) -> Option<u32> {
        self.won.iter().any(|e| e == event).then_some(1)
    }
    fn holds(&self, license: &str) -> bool {
        self.license.as_deref() == Some(license)
    }
}

/// GT2's garage drivetrain class as the label the rules use.
const CLASS: [&str; 5] = ["FR", "FF", "4WD", "MR", "RR"];

#[test]
#[ignore = "needs a GT2 disc image and the earlier port's career.tsv"]
fn rules_equal_legacy() {
    let tsv = std::fs::read_to_string(var("GT2_CAREER_REF", ".cache/gt-legacy/prizes/legacy-ref").join("career.tsv"))
        .expect("the earlier port's career.tsv");
    let disc_path = std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image");
    let img = Image::open(&disc_path).expect("disc image");
    let disc = Gt2Disc::open(&img).expect("GT2.VOL");
    let (classic, _) = title_gt2::classic::events_record(&disc).expect("the event records");
    let (tables, _) = career_tables(&disc).expect("the career tables");
    let CareerRecords { events, licenses, .. } = career_records(&classic, &tables).expect("the mapping");

    // native ID -> (event, round)
    let mut by_native: BTreeMap<&str, (&Event, usize)> = BTreeMap::new();
    for e in events.iter().filter(|e| param_text(&e.params, "source") == Some("gt_mode")) {
        assert!(unknown_rules(e).is_empty(), "{}: rules the crate does not know: {:?}", e.id, unknown_rules(e));
        for (k, r) in e.races.iter().enumerate() {
            by_native.insert(param_text(&r.params, "native_id").expect("a native ID"), (e, k));
        }
    }
    let national: Vec<String> = tables.pro_league_needs.iter().map(|n| event_id(n)).collect();
    let pro: Vec<String> = tables.world_cup_needs.iter().map(|n| event_id(n)).collect();
    let won = |list: &[String], mode: &str| -> Vec<String> {
        match mode {
            "1" => list.to_vec(),
            "2" => list[..list.len() - 1].to_vec(),
            _ => Vec::new(),
        }
    };

    // the license (ladder index) whose prize record a GT Mode ID is
    let prize_record = |id: &str| LICENSES.iter().position(|l| id == format!("{}00", l.1));
    let dirt = ["dirt"];
    let mut n: BTreeMap<&str, usize> = BTreeMap::new();
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    let mut skipped = 0;
    let mut most = 0;
    for line in tsv.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let what = f[0];
        match what {
            "single" | "round" | "title" => {
                let Some(&(e, _)) = by_native.get(f[1]) else {
                    // a license's prize record pays no money
                    assert!(prize_record(f[1]).is_some() && f[3..7].iter().all(|v| *v == "0"), "{line}");
                    continue;
                };
                let k: u32 = num(f[2]);
                let finish = match what {
                    "single" => {
                        assert_ne!(e.kind, EventKind::Series, "{}", f[1]);
                        career::payout::finish_of(e, k)
                    }
                    "round" => {
                        assert_eq!(career::payout::finish_of(e, k), Finish::Round { place: k }, "{}", f[1]);
                        Finish::Round { place: k }
                    }
                    _ => Finish::Series { standing: k },
                };
                let gt2 = payout(e, finish, &Rules::GT2);
                let ours = payout(e, finish, &Rules::OURS);
                assert_eq!(
                    (gt2.credits, gt2.prize_total, ours.credits, ours.prize_total),
                    (num(f[3]), num(f[4]), num(f[5]), num(f[6])),
                    "{line}"
                );
                // a new career's 10,000 Cr. is far from the limit: the credits grow by the payout
                assert_eq!(add_credits(10_000, gt2.credits, &Rules::GT2), 10_000 + gt2.credits);
                if what == "round" {
                    assert_eq!(Some(&gt2.points), tables.points.get(k as usize - 1), "{line}");
                }
                // a prize car only for a win or a title
                let wins = what != "round" && k == 1;
                most = most.max(ours.credits);
                assert_eq!(gt2.candidates.is_empty(), !wins || e.rewards.prizes.is_empty(), "{line}");
            }
            "pick" => {
                let Some(&(e, _)) = by_native.get(f[1]) else {
                    // a license's prize record: its one car is the license's all-gold car
                    let l = &licenses[prize_record(f[1]).expect("a license prize record")];
                    assert_eq!(l.rewards.prizes.len(), 1, "{line}");
                    assert_eq!(pick(&[&l.rewards.prizes[0]], 0).expect("a known pick")[0].car, car_id(num(f[3])), "{line}");
                    continue;
                };
                let finish = if e.kind == EventKind::Series { Finish::Series { standing: 1 } } else { Finish::Race { place: 1 } };
                let p = payout(e, finish, &Rules::GT2);
                let draw = ClassicRng::new(num(f[2])).next_draw();
                let got = pick(&p.candidates, draw).expect("a known pick");
                assert_eq!(got.len(), 1, "{line}");
                assert_eq!(got[0].car, car_id(num(f[3])), "{line}");
            }
            "gold" => {
                let id = event_id(f[1]);
                let l = licenses.iter().find(|l| l.tests.contains(&id)).expect("the test's license");
                let at = l.tests.iter().position(|t| *t == id).unwrap();
                let after = vec![Some(0); l.tests.len()];
                let mut before = after.clone();
                before[at] = None;
                let got: Vec<String> = license_prizes(l, &before, &after).iter().map(|p| p.car.clone()).collect();
                let want: Vec<String> = list(f[2]).iter().map(|c| car_id(num(c))).collect();
                assert_eq!(got, want, "{line}");
                // silver on this test: no car; all gold already: no car again
                before[at] = Some(1);
                assert!(license_prizes(l, &after, &after).is_empty() && license_prizes(l, &before, &before).is_empty());
            }
            "cap" => {
                let (have, add): (i64, i64) = (num(f[1]), num(f[2]));
                assert_eq!(add_credits(have, add, &Rules::GT2), num(f[3]), "{line}");
                assert_eq!(add_credits(have, add, &Rules::OURS), num(f[4]), "{line}");
            }
            "series" => {
                let mut totals = vec![0i64; 6];
                for round in f[1].split(';') {
                    for (car, place) in list(round).iter().enumerate() {
                        totals[car] += i64::from(*tables.points.get(num::<usize>(place) - 1).unwrap_or(&0));
                    }
                }
                assert_eq!(totals, list(f[2]).iter().map(|t| num::<i64>(t)).collect::<Vec<_>>(), "{line}");
                assert_eq!(standings(&totals), list(f[3]).iter().map(|t| num::<usize>(t)).collect::<Vec<_>>(), "{line}");
                assert_eq!(standing_of(&totals, 0), num(f[4]), "{line}");
            }
            "take" => {
                // record order S, IA, IB, IC, A, B
                let level = 5 - num::<usize>(f[1]);
                let below = level.checked_sub(1).map(|b| license_id(LICENSES[b].0));
                let case = Case {
                    won: Vec::new(),
                    license: below.filter(|_| f[2] == "1"),
                };
                assert_eq!(may_take(&licenses[level], &case), f[3] == "1", "{line}");
            }
            "entry" => {
                let Some(&(e, 0)) = by_native.get(f[1]) else {
                    skipped += 1;
                    continue;
                };
                let car = car_id(num(f[3]));
                let tires: &[&str] = if f[9] == "1" { &dirt } else { &[] };
                let entrant = Entrant {
                    car: &car,
                    drivetrain: CLASS[num::<usize>(f[4])],
                    power: disc_ps_limit_hp(num(f[5])),
                    turbo: f[6] != "0",
                    racing_modification: f[7] != "0",
                    tuning_parts: f[8] == "1",
                    tires,
                    ..Entrant::default()
                };
                let record: usize = num(f[10]);
                let mut case = Case {
                    won: won(&national, f[11]),
                    license: (record < 6).then(|| license_id(LICENSES[5 - record].0)),
                };
                case.won.extend(won(&pro, f[12]));
                let got = may_enter(e, &licenses, (f[2] == "1").then_some(&entrant), &case);
                let code = match &got {
                    Ok(()) => 1,
                    Err(Refusal::NoCar) => -1,
                    Err(Refusal::Tires(_)) => -2,
                    Err(Refusal::License(_)) => -3,
                    Err(Refusal::Drivetrain) => -4,
                    Err(Refusal::Aspiration) => -5,
                    Err(Refusal::Tuning) => -6,
                    Err(Refusal::Power) => -7,
                    Err(Refusal::NotEligible) => -8,
                    Err(Refusal::Requires(id)) if national.contains(id) => -9,
                    Err(Refusal::Requires(_)) => -10,
                    Err(r) => panic!("{line}: not an answer GT2 gives: {r:?}"),
                };
                assert_eq!(code, num::<i32>(f[13]), "{line}: got {got:?}");
                // the facts only the other titles' events ask for change nothing here
                let known = Entrant {
                    weight_kg: Some(1),
                    length_mm: Some(1),
                    year: Some(1),
                    country: Some("XX"),
                    kind: Some("race"),
                    tire_class: Some(TireClass::Racing),
                    ..entrant.clone()
                };
                assert_eq!(may_enter(e, &licenses, (f[2] == "1").then_some(&known), &case), got, "{line}");
                let name = match got {
                    Ok(()) => "may enter".to_string(),
                    Err(r) => format!("{r:?}").split('(').next().unwrap().to_string(),
                };
                *refusals.entry(name).or_default() += 1;
            }
            _ => continue,
        }
        *n.entry(what).or_default() += 1;
    }
    println!("lines equal to the earlier port's results: {n:?}");
    println!("entry cases by answer: {refusals:?}; skipped (later rounds and license prize records): {skipped}");
    // the game's limit is GT2's own largest payment: none of its payments is cut (each line above compared with
    // the earlier port's)
    println!("GT2's largest payment: {most} Cr.");
    assert_eq!(Rules::OURS.payment_cap, Some(most));
    // every kind of line was there, and every answer of the entry check was reached
    for what in ["single", "round", "title", "pick", "gold", "cap", "series", "take", "entry"] {
        assert!(n.get(what).copied().unwrap_or(0) > 0, "no {what} lines");
    }
    for answer in ["may enter", "NoCar", "Requires", "Tires", "License", "Drivetrain", "Aspiration", "Tuning", "Power", "NotEligible"] {
        assert!(refusals.contains_key(answer), "no entry case answered {answer}");
    }
}
