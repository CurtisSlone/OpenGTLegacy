//! An install's finished racing lines against the record of them in git (`data/race-lines.tsv`):
//! a fresh install of GT1, GT3 and GT4 from the discs named there gives every course the lines it had when the table was
//! written, and the race gets from them what the rules themselves give.
//!
//! `cargo test --release -p course --test race_lines -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder holding the
//! `gt1`, `gt3` and `gt4` OVols (default `~/.cache/gt-legacy/ovol`). Read only. Another region's disc has other course
//! records: the test names those and fails without judging their lines.

use std::collections::BTreeMap;
use std::path::PathBuf;

use course::present::{PresentOptions, present};
use course::race_lines::{COLUMNS, RULES, make, present_with, record_sum, row};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::{course::Physics, origin::Origin, race_lines::RaceLines};

#[test]
#[ignore = "needs the installed GT1, GT3 and GT4 OVol roots (GTL_OVOL_ROOT)"]
fn an_install_has_the_recorded_lines() {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    let root = std::env::var_os("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(home);
    let table = include_str!("../data/race-lines.tsv");
    let discs: BTreeMap<&str, &str> =
        table.lines().filter_map(|l| l.strip_prefix("# ")?.split_once(" disc: ")).collect();
    let mut want: BTreeMap<&str, &str> = table
        .lines()
        .filter(|l| !l.starts_with('#') && *l != COLUMNS)
        .filter_map(|l| Some((l.split('\t').next()?, l)))
        .collect();
    let (mut other, mut wrong, mut n) = (Vec::new(), Vec::new(), 0);
    for t in ["gt1", "gt3", "gt4"] {
        let o = Ovol::open(&root.join(t)).unwrap_or_else(|e| panic!("{t} is not installed in {}: {e}", root.display()));
        let ids: Vec<String> = want.keys().filter(|id| id.starts_with(t)).map(|id| id.to_string()).collect();
        assert!(!ids.is_empty(), "{t}: no course in the table");
        for id in ids {
            let line = want.remove(id.as_str()).expect("just listed");
            let key = |kind: Kind| Key { id: id.clone(), kind: kind.tag(), sub: 0 };
            let disc = match o.read_record::<Origin>(&key(Kind::Origin)) {
                Some(Ok(or)) => or.found_on.first().map(|f| f.disc.clone()).unwrap_or_default(),
                _ => String::new(),
            };
            let p: Physics = match o.read_record(&key(Kind::Physics)) {
                Some(p) => p.unwrap_or_else(|e| panic!("{id}: {e}")),
                None => {
                    other.push(format!("{id}: not in this install"));
                    continue;
                }
            };
            if Some(record_sum(&p).unwrap().as_str()) != line.split('\t').nth(1) {
                let same = discs.get(t).is_some_and(|d| *d == disc);
                other.push(match same {
                    true => format!("{id}: the same disc, but the installer reads its course otherwise than when the table was written"),
                    false => format!("{id}: the course of another disc version ({disc}; the table has {})", discs[t]),
                });
                continue;
            }
            n += 1;
            let l: RaceLines = match o.read_record(&key(Kind::RaceLines)) {
                Some(l) => l.unwrap_or_else(|e| panic!("{id}: {e}")),
                None => {
                    wrong.push(format!("{id}: no racing lines: installed by an installer from before them"));
                    continue;
                }
            };
            if l.rules != RULES {
                wrong.push(format!("{id}: lines by the rules of version {}, this build has {RULES}", l.rules));
                continue;
            }
            let now = row(&p, &l).unwrap();
            if now != line {
                wrong.push(format!("{id}: other lines than recorded\n  recorded {line}\n  install  {now}"));
            }
            // GT2 finds a place on a line by its nodes' rising distances
            if let Some(p) = &l.pits {
                assert!(p.line.windows(2).all(|w| w[0].distance <= w[1].distance), "{id}: its pit line does not begin at the lap line");
            }
            // the race on the stored lines is the race on what the rules give, all of it
            assert!(make(&p).unwrap() == l, "{id}: the rules do not give the install's lines");
            for pit_lane in [false, true] {
                let o = PresentOptions { pit_lane, ..PresentOptions::default() };
                let (a, b) = (present_with(&p, &l, pit_lane).unwrap(), present(&p, &o).unwrap());
                let same = a.course == b.course && a.ai_lines.ai == b.ai_lines.ai && a.wide == b.wide;
                assert!(same && a.pits.as_ref().err() == b.pits.as_ref().err(), "{id} pit lane {pit_lane}");
            }
        }
    }
    println!("{n} courses of the recorded discs, {} wrong; {} courses not comparable", wrong.len(), other.len());
    for l in wrong.iter().chain(&other) {
        println!("{l}");
    }
    assert!(wrong.is_empty(), "{} courses have other racing lines than recorded", wrong.len());
    assert!(other.is_empty(), "{} courses are not those of the recorded discs: their lines were not judged", other.len());
}
