//! The installs with generated part options against the installs before them: every
//! entry of both by key, compared by the SHA-256 of its unpacked bytes. Only two things may differ: a car record's
//! `tuning` (None before), and the version of the car data tool in an `Origin`. Everything else (every other
//! field of every car, every course, cell, texture set, disc part, catalog and meta entry, the kind versions, the
//! set of keys) must be the same. One more case is counted and allowed: a course `Physics` record whose bytes
//! differ and whose decoded values are equal (an install from before a field was added to the record).
//!
//! `cargo test --release -p installer --test install_diff -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the
//! folder of the installs before (default `~/.cache/gt-legacy/ovol`, read only); `GENPARTS_OVOLS`: the folder of
//! the new ones (default `~/.cache/gt-legacy/genparts/ovol`). `GENPARTS_OUT`: a folder for `install-diff.md`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::Car;
use ovol::models::records::course::Physics;
use ovol::models::records::origin::Origin;

fn var(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(default))
}

type Entries = BTreeMap<(String, String, u32, u32), (u32, [u8; 32])>;

/// Every entry of an OVol folder: (volume, id, kind tag, sub) -> (kind version, SHA-256 of the unpacked bytes).
fn entries(o: &Ovol) -> Entries {
    let mut m = Entries::new();
    for (name, vol) in &o.volumes {
        for i in 0..vol.index.len() {
            let r = vol.index.row(i);
            m.insert(
                (name.dir().to_string(), vol.index.id(r.id).to_string(), r.kind, r.sub),
                (r.kind_version, r.sha_unpacked),
            );
        }
    }
    m
}

fn key(k: &(String, String, u32, u32)) -> Key {
    Key {
        id: k.1.clone(),
        kind: k.2,
        sub: k.3,
    }
}

#[test]
#[ignore = "needs the installs before and the installs with part options"]
fn only_tuning_and_versions_differ() {
    let before = var("GTL_OVOL_ROOT", ".cache/gt-legacy/ovol");
    let after = var("GENPARTS_OVOLS", ".cache/gt-legacy/genparts/ovol");
    let mut md = String::new();
    let mut bad: Vec<String> = Vec::new();
    for title in ["gt1", "gt3", "gt4"] {
        let (a, b) = (
            Ovol::open(&before.join(title)).expect("the install before"),
            Ovol::open(&after.join(title)).expect("the new install"),
        );
        let (ea, eb) = (entries(&a), entries(&b));
        let only_a: Vec<_> = ea.keys().filter(|k| !eb.contains_key(*k)).collect();
        let only_b: Vec<_> = eb.keys().filter(|k| !ea.contains_key(*k)).collect();
        for k in only_a.iter().chain(&only_b) {
            bad.push(format!("{title}: {k:?} is in one install only"));
        }
        let (mut same, mut tuned, mut versions, mut options, mut ops) = (0usize, 0usize, 0usize, 0usize, 0usize);
        let mut reencoded = 0usize;
        let mut steps: BTreeMap<String, usize> = BTreeMap::new();
        for (k, (va, sa)) in &ea {
            let Some((vb, sb)) = eb.get(k) else { continue };
            if va != vb {
                bad.push(format!("{title}: {k:?}: kind version {va} -> {vb}"));
            }
            if sa == sb {
                same += 1;
                continue;
            }
            let kind = Kind::from_tag(k.2);
            if kind == Some(Kind::Car) {
                let old: Car = a.read_record(&key(k)).expect("a car").expect("a car that decodes");
                let mut new: Car = b.read_record(&key(k)).expect("a car").expect("a car that decodes");
                let Some(t) = new.tuning.take() else {
                    bad.push(format!("{title}: {}: the car differs and has no tuning", k.1));
                    continue;
                };
                if old.tuning.is_some() || old != new {
                    bad.push(format!("{title}: {}: the car differs beyond its tuning", k.1));
                    continue;
                }
                tuned += 1;
                options += t.parts.len();
                ops += t.parts.iter().map(|p| p.effect.len()).sum::<usize>();
                if t.parts.len() != 50 || !t.stock.is_empty() || t.parts.iter().any(|p| !p.params.is_empty()) {
                    bad.push(format!(
                        "{title}: {}: not 50 options with no stock list and no params",
                        k.1
                    ));
                }
            } else if kind == Some(Kind::Origin) {
                let old: Origin = a
                    .read_record(&key(k))
                    .expect("an origin")
                    .expect("an origin that decodes");
                let mut new: Origin = b
                    .read_record(&key(k))
                    .expect("an origin")
                    .expect("an origin that decodes");
                if old.made_by.len() != new.made_by.len() {
                    bad.push(format!("{title}: {}: the origin's steps differ", k.1));
                    continue;
                }
                for (o, n) in old.made_by.iter().zip(new.made_by.iter_mut()) {
                    if o.tool.name == n.tool.name && o.tool.version != n.tool.version {
                        *steps
                            .entry(format!("{} {:?} -> {:?}", n.tool.name, o.tool.version, n.tool.version))
                            .or_default() += 1;
                        n.tool.version = o.tool.version;
                    }
                }
                if old == new {
                    versions += 1;
                } else {
                    bad.push(format!("{title}: {}: the origin differs beyond a tool version", k.1));
                }
            } else if kind == Some(Kind::Physics) {
                // the same values in other bytes: the install before was written before a field was added to
                // the record (`Physics.snow`), which this build always writes
                let old: Physics = a.read_record(&key(k)).expect("physics").expect("physics that decodes");
                let new: Physics = b.read_record(&key(k)).expect("physics").expect("physics that decodes");
                if old == new {
                    reencoded += 1;
                } else {
                    bad.push(format!("{title}: {}: the course physics differs in its values", k.1));
                }
            } else {
                bad.push(format!("{title}: {k:?}: differs ({kind:?})"));
            }
        }
        let _ = writeln!(
            md,
            "* **{title}**: {} entries before, {} after; {} only before, {} only after; {same} the same; {tuned} car records differ only by `tuning` ({options} options, {ops} operations); {versions} origins differ only by a tool version ({}); {reencoded} course physics records hold the same values in other bytes (written before `Physics.snow` was added to the record).",
            ea.len(),
            eb.len(),
            only_a.len(),
            only_b.len(),
            steps
                .iter()
                .map(|(s, n)| format!("{s}: {n}"))
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    let _ = writeln!(md, "\nOther differences: {}", bad.len());
    for l in bad.iter().take(60) {
        let _ = writeln!(md, "* {l}");
    }
    println!("{md}");
    if let Some(dir) = std::env::var_os("GENPARTS_OUT").map(PathBuf::from) {
        std::fs::create_dir_all(&dir).expect("the out folder");
        std::fs::write(dir.join("install-diff.md"), &md).expect("the summary");
    }
    assert!(bad.is_empty(), "{} differences beyond tuning and versions", bad.len());
}
