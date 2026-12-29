//! Imported cars presented to GT2 (`vehicle::Presenter`) against the earlier port's presentation of the same
//! cars: per car, the stock race spec GT2's builder makes (`spec`), the
//! spec after race init's gearbox refill and model fix-ups (`init`), the fitted model box (`box`) and a GT3 car's
//! race start (`gt3_race`: added mass, unsprung bytes), compared as `Debug` text by content ID. Prints equal /
//! differ / accepted / missing per title, the first differing field of each car, and writes `compare-<title>.tsv`
//! beside the reference. `accepted`: every difference of the car is a listed one (`presented_legacy_accepted.tsv`
//! in this folder: differences by design, each with its reason).
//!
//! `cargo test --release -p physics --test presented_legacy -- --ignored --nocapture`. `GT2_INSTALLED` (default
//! `~/.cache/gt-legacy/ovol/gt2`), `GTL_OVOLS` (the titles' installed volumes, default `~/.cache/gt-legacy/ovol`),
//! `G5_CAR_REF` (default `~/.cache/gt-legacy/g5/legacy-ref-car`), `G5_TITLES` (default `gt4,gt3,gt1`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::{Car, CarKind};
use profile_classic::load::{self, ClassicData};

mod common;
use common::{ids, var};

/// The first differing field: the last `name:` before the first differing byte, with both values.
fn first_diff(got: &str, want: &str) -> Option<String> {
    if got == want {
        return None;
    }
    let at = got.bytes().zip(want.bytes()).take_while(|(a, b)| a == b).count();
    let head = &got[..at];
    let field = head
        .rfind(": ")
        .map(|e| {
            let s = head[..e]
                .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
                .map_or(0, |i| i + 1);
            head[s..e].to_string()
        })
        .unwrap_or_default();
    let tail = |s: &str| s[at..].chars().take(24).collect::<String>();
    Some(format!("{field}: ours {} legacy {}", tail(got), tail(want)))
}

/// The text with each `name: Type { .. }` block removed (the fields a record gap decides).
fn mask(s: &str, names: &[&str]) -> String {
    let mut out = s.to_string();
    for n in names {
        while let Some(at) = out.find(n) {
            let Some(open) = out[at..].find('{').map(|o| at + o) else {
                break;
            };
            let mut depth = 0;
            let mut end = out.len();
            for (i, c) in out[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            out.replace_range(at..end, "#");
        }
    }
    out
}

/// The record gaps GT4 records had before GT4 data version 8 (no LSD rows, no turbine kit).
const GAPS: &[&str] = &["lsd: Lsd", "turbo: Turbo"];

/// The listed differences (`presented_legacy_accepted.tsv`): (title, cars or every car, field names, reason).
const ACCEPTED: &str = include_str!("presented_legacy_accepted.tsv");

struct Accepted {
    title: String,
    cars: Option<Vec<String>>,
    fields: Vec<String>,
    reason: String,
}

fn accepted() -> Vec<Accepted> {
    ACCEPTED
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let c: Vec<&str> = l.splitn(5, '\t').collect();
            Some(Accepted {
                title: c.first()?.to_string(),
                cars: (*c.get(1)? != "*").then(|| c[1].split(',').map(str::to_string).collect()),
                fields: c.get(2)?.split(',').map(str::to_string).collect(),
                reason: c.get(3)?.to_string(),
            })
        })
        .collect()
}

/// The text with each listed field's value replaced by `#` (`name: value`, the value up to the next `,` or closing
/// bracket at its own depth; `*` masks the whole text).
fn mask_fields(s: &str, names: &[&str]) -> String {
    if names.contains(&"*") {
        return "#".into();
    }
    let mut out = s.to_string();
    for n in names {
        let pat = format!("{n}: ");
        let mut from = 0;
        while let Some(rel) = out[from..].find(&pat) {
            let at = from + rel;
            let v = at + pat.len();
            if out[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                from = v;
                continue;
            }
            let mut depth = 0i32;
            let mut end = out.len();
            for (i, c) in out[v..].char_indices() {
                match c {
                    '[' | '{' | '(' => depth += 1,
                    ']' | '}' | ')' | ',' if depth == 0 => {
                        end = v + i;
                        break;
                    }
                    ']' | '}' | ')' => depth -= 1,
                    _ => {}
                }
            }
            out.replace_range(v..end, "#");
            from = v + 1;
        }
    }
    out
}

#[test]
#[ignore = "needs installed OVols and legacy-ref's car reference"]
fn presented_cars_match_legacy() {
    let gt2 = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("GT2's installed volume");
    let data = ClassicData::read(&gt2).expect("GT2's classic data");
    let presenter = vehicle::Presenter::new(&gt2).expect("the presenter");
    let refs = var("G5_CAR_REF", ".cache/gt-legacy/g5/legacy-ref-car");
    let ovols = var("GTL_OVOLS", ".cache/gt-legacy/ovol");
    let titles = std::env::var("G5_TITLES").unwrap_or_else(|_| "gt4,gt3,gt1".into());
    for title in titles.split(',') {
        let o = Ovol::open(&ovols.join(title)).expect("the title's installed volume");
        let (mut equal, mut differ, mut missing, mut gaps_only, mut accepted_n) = (0, 0, 0, 0, 0);
        let acc = accepted();
        let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
        let mut causes: BTreeMap<String, usize> = BTreeMap::new();
        let mut tsv = String::new();
        for id in ids(&o, Kind::Car) {
            let want = std::fs::read_to_string(refs.join(format!("{id}.txt"))).unwrap_or_default();
            let line = |p: &str| want.lines().find_map(|l| l.strip_prefix(p)).map(str::to_string);
            let (ws, wi, wb) = (line("spec "), line("init "), line("box "));
            let key = Key {
                id: id.clone(),
                kind: Kind::Car.tag(),
                sub: 0,
            };
            let mut car: Option<Car> = o.read_record::<Car>(&key).and_then(Result::ok);
            // counterfactual: the car's kind as the earlier port raced it (`own` zz01r / zz01n)
            if std::env::var_os("G5_KIND_FROM_LEGACY").is_some()
                && !id.starts_with("gt3-")
                && let (Some(c), Some(own)) = (car.as_mut(), line("own "))
            {
                let k = if own.ends_with('r') {
                    CarKind::Race
                } else {
                    CarKind::Road
                };
                if c.description.kind.unwrap_or(CarKind::Road) != k
                    && !(k == CarKind::Race && c.description.kind == Some(CarKind::Rally))
                {
                    c.description.kind = Some(k);
                }
            }
            let got = car.as_ref().map(|c| presenter.present(c));
            if let (Some(dir), Some(Err(e))) = (std::env::var_os("G5_DUMP"), got.as_ref()) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(PathBuf::from(&dir).join(format!("{id}.txt")), format!("error {e}\n"));
            }
            if let (Some(dir), None) = (std::env::var_os("G5_DUMP"), car.as_ref()) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(
                    PathBuf::from(&dir).join(format!("{id}.txt")),
                    "error unreadable record\n",
                );
            }
            let row = match (got, ws) {
                (None, _) => {
                    missing += 1;
                    "missing\tunreadable record".to_string()
                }
                (Some(Err(e)), None) => {
                    missing += 1;
                    format!("missing\tneither presents (ours: {e})")
                }
                (Some(Err(e)), Some(_)) => {
                    missing += 1;
                    *causes
                        .entry(format!("ours fails: {}", e.split(':').next().unwrap_or("")))
                        .or_default() += 1;
                    format!("missing\tours fails: {e}")
                }
                (Some(Ok(p)), None) => {
                    if let Some(dir) = std::env::var_os("G5_DUMP") {
                        let mut t = format!("unoffered_by_legacy\ncar_code {}\n", p.car_code);
                        for n in &p.notes {
                            t.push_str(&format!("note {n}\n"));
                        }
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::fs::write(PathBuf::from(&dir).join(format!("{id}.txt")), t);
                    }
                    missing += 1;
                    "missing\tlegacy does not offer it".to_string()
                }
                (Some(Ok(p)), Some(ws)) => {
                    let (spec, _) = load::presented_spec(&p);
                    let init = load::race_init_spec(spec.clone(), &data.gear_fill, &p.model);
                    let gs = format!("{spec:?}");
                    let gi = format!("{init:?}");
                    let gb = format!("{:?}", p.model);
                    // the earlier port's box line has no car code
                    let gb = gb.replace(&format!("car: {}, ", p.car_code), "");
                    let gb = gb.replace("CarModelBox", "ModelBox");
                    if let Some(dir) = std::env::var_os("G5_DUMP") {
                        let rs = p.rows.race_start.map_or_else(
                            || "none".to_string(),
                            |r| format!("+{} kg, unsprung {:?}", r.mass_add_kg, r.unsprung_x4),
                        );
                        let mut t = format!(
                            "spec {gs}\nbox {gb}\ninit {gi}\ngt3_race {rs}\ncar_code {}\n",
                            p.car_code
                        );
                        for n in &p.notes {
                            t.push_str(&format!("note {n}\n"));
                        }
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::fs::write(PathBuf::from(&dir).join(format!("{id}.txt")), t);
                    }
                    let d = first_diff(&gs, &ws)
                        .map(|d| format!("spec {d}"))
                        .or_else(|| {
                            wb.as_deref()
                                .and_then(|wb| first_diff(&gb, wb))
                                .map(|d| format!("box {d}"))
                        })
                        .or_else(|| {
                            wi.as_deref()
                                .and_then(|wi| first_diff(&gi, wi))
                                .map(|d| format!("init {d}"))
                        })
                        .or_else(|| {
                            // the earlier port's GT3 race start (`+120 kg, unsprung Some([40, 40])`)
                            let want = line("gt3_race ")?;
                            let got = p.rows.race_start.map_or_else(
                                || "none".to_string(),
                                |r| format!("+{} kg, unsprung {:?}", r.mass_add_kg, r.unsprung_x4),
                            );
                            first_diff(&got, &want).map(|d| format!("gt3_race {d}"))
                        });
                    let rest_equal = d.is_some()
                        && mask(&gs, GAPS) == mask(&ws, GAPS)
                        && wi.as_deref().is_none_or(|wi| mask(&gi, GAPS) == mask(wi, GAPS))
                        && wb.as_deref().is_none_or(|wb| gb == wb);
                    if rest_equal {
                        gaps_only += 1;
                    }
                    // the listed differences of this car: equal once they are masked on both sides
                    let listed: Vec<&Accepted> = acc
                        .iter()
                        .filter(|a| id.starts_with(&format!("{}-", a.title)))
                        .filter(|a| a.cars.as_ref().is_none_or(|c| c.contains(&id)))
                        .collect();
                    let names: Vec<&str> = listed
                        .iter()
                        .flat_map(|a| a.fields.iter().map(String::as_str))
                        .collect();
                    let same =
                        |g: &str, w: Option<&str>| w.is_none_or(|w| mask_fields(g, &names) == mask_fields(w, &names));
                    let race_got = p.rows.race_start.map_or_else(
                        || "none".to_string(),
                        |r| format!("+{} kg, unsprung {:?}", r.mass_add_kg, r.unsprung_x4),
                    );
                    let is_accepted = d.is_some()
                        && !names.is_empty()
                        && same(&gs, Some(&ws))
                        && same(&gi, wi.as_deref())
                        && same(&gb, wb.as_deref())
                        && line("gt3_race ").is_none_or(|w| w == race_got || names.contains(&"*"));
                    match d {
                        None => {
                            equal += 1;
                            "equal\t".to_string()
                        }
                        Some(d) if is_accepted => {
                            accepted_n += 1;
                            let why: Vec<&str> = listed.iter().map(|a| a.reason.as_str()).collect();
                            for w in &why {
                                *reasons.entry((*w).to_string()).or_default() += 1;
                            }
                            format!("accepted\t{} ({d})", why.join(", "))
                        }
                        Some(d) => {
                            differ += 1;
                            let race_gap = line("own ").as_deref() == Some("zz01r") && p.spec.kind != CarKind::Race;
                            let d = if race_gap {
                                format!("kind race (legacy; the record has none): {d}")
                            } else {
                                d
                            };
                            let sib = line("derived_from ").filter(|x| x != "None");
                            let d = match sib {
                                Some(x) => format!(
                                    "{d} [legacy rows of {x}; ours {}]",
                                    p.notes.first().map_or("", String::as_str)
                                ),
                                None => format!("{d} [ours {}]", p.notes.first().map_or("", String::as_str)),
                            };
                            let f = if d.starts_with("kind race") {
                                "kind race (record has none)".to_string()
                            } else if p.notes.iter().any(|n| n.starts_with("gear count")) {
                                "gear count (record has no ratios)".to_string()
                            } else if d.contains("[legacy rows of") {
                                "legacy used a sibling's rows".to_string()
                            } else {
                                d.split(": ours").next().unwrap_or("").to_string()
                            };
                            *causes.entry(f).or_default() += 1;
                            format!("differ\t{d}")
                        }
                    }
                }
            };
            tsv.push_str(&format!("{id}\t{row}\n"));
        }
        let _ = std::fs::write(refs.join(format!("../compare-{title}.tsv")), &tsv);
        println!(
            "{title}: equal {equal}, differ {differ} ({gaps_only} equal outside the LSD and turbo), accepted \
             {accepted_n}, missing {missing}"
        );
        for (k, n) in &reasons {
            println!("  accepted {n:5}  {k}");
        }
        let mut c: Vec<_> = causes.into_iter().collect();
        c.sort_by(|a, b| b.1.cmp(&a.1));
        for (k, n) in c.iter().take(25) {
            println!("  {n:5}  {k}");
        }
    }
}

/// What the installed car records hold of the fields the earlier port's presentation reads (counts per title).
#[test]
#[ignore = "needs installed OVols"]
fn record_census() {
    let ovols = var("GTL_OVOLS", ".cache/gt-legacy/ovol");
    for title in ["gt4", "gt3", "gt1"] {
        let o = Ovol::open(&ovols.join(title)).expect("the title's installed volume");
        let mut n: BTreeMap<String, usize> = BTreeMap::new();
        let mut bump = |k: String| *n.entry(k).or_default() += 1;
        for id in ids(&o, Kind::Car) {
            let key = Key {
                id: id.clone(),
                kind: Kind::Car.tag(),
                sub: 0,
            };
            let Some(Ok(c)) = o.read_record::<Car>(&key) else {
                bump("unreadable".into());
                continue;
            };
            let s = &c.spec;
            bump("cars".into());
            bump(format!("kind {:?}", c.description.kind));
            bump(format!("diffs some {}", s.diffs.iter().filter(|d| d.is_some()).count()));
            bump(format!(
                "turbo {}",
                if s.engine.turbo.is_some() { "some" } else { "none" }
            ));
            bump(format!("aero.cl {}", s.aero.cl.iter().filter(|d| d.is_some()).count()));
            bump(format!(
                "ratios {}",
                match &s.gearbox.ratios {
                    None => "none".to_string(),
                    Some(r) => format!("{}", r.len()),
                }
            ));
            bump(format!("redline {}", s.engine.redline_rpm.is_some()));
            bump(format!("stabilizer {}", s.axles[0].stabilizer_step.is_some()));
            bump(format!("track {}", s.body.track_m[0].is_some()));
            bump(format!("awd_mode {}", s.drivetrain.awd_mode_raw.is_some()));
            bump(format!(
                "tuning {}",
                c.tuning.as_ref().map_or(0, |t| t.parts.len()).min(1)
            ));
            if s.body.mass_kg.is_none() {
                bump(format!("no mass: variant_of {}", c.description.variant_of.is_some()));
                bump(format!("no mass: rows {}", c.rows.len()));
            }
        }
        println!("== {title}");
        for (k, v) in &n {
            println!("  {v:5}  {k}");
        }
    }
}
