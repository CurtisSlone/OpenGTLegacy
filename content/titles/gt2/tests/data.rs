//! GT2's data records (installer step 3, `title_gt2::install`) built straight from the disc, compared with a
//! converted OVol record by record (run with `--ignored`; needs the player's disc and the OVol, both read only).
//!
//! `cargo test -p title-gt2 --test data -- --ignored --nocapture`. `GT2_DISC` (the disc image), `GT2_OVOL` (the
//! converted OVol, default `~/.cache/gt-legacy/ovol-v2-1203b`), `GT2_REPORT` (a file for the full report).
//!
//! Counted per part: identical, identical once the OVol's ID is lowercased (IDs inside records are lowercase
//! like their keys), differing (with the first differing line), and items one side lacks. The test fails only on
//! a build error or a physics record that differs beyond the ID's case: the other parts differ by design (the
//! converted OVol's GT2 cars hold no description or spec, its origins name a loose data folder) and are reported.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::VolumeName;
use ovol::models::records::car::{Car, Description};
use ovol::models::records::catalog::{CATALOG_ID, CarLine, Catalog, CourseLine};
use ovol::models::records::course::Physics;
use ovol::models::records::origin::Origin;
use ovol::models::records::spec::CarSpec;
use title_gt2::vol::Gt2Disc;
use title_gt2::{install, parts};

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

fn ovol_path() -> PathBuf {
    std::env::var_os("GT2_OVOL")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol-v2-1203b"))
}

/// A record of the OVol's GT2 volume.
fn record<T: Codec>(o: &Ovol, id: &str, kind: Kind) -> Option<T> {
    let v = &o.volumes.iter().find(|(n, _)| *n == VolumeName::Gt2)?.1;
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    let u = v.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

/// The OVol's GT2 content IDs of `kind` (disc parts left out).
fn ids(o: &Ovol, kind: Kind) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (n, v) in &o.volumes {
        if *n != VolumeName::Gt2 {
            continue;
        }
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            let id = v.index.id(r.id);
            if r.kind == kind.tag() && !id.starts_with("gt2-disc-") {
                out.insert(id.to_string());
            }
        }
    }
    out
}

/// The first line where two values' pretty `Debug` text differs, with the field lines above it.
fn first_diff(a: &str, b: &str) -> String {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let n = la.iter().zip(&lb).take_while(|(x, y)| x == y).count();
    let mut path = Vec::new();
    let mut depth = usize::MAX;
    for l in la[..n].iter().rev() {
        let d = l.len() - l.trim_start().len();
        if d < depth && l.trim_end().ends_with(['{', '[', '(']) {
            path.push(l.trim().to_string());
            depth = d;
        }
    }
    path.reverse();
    format!(
        "line {n}: {} | got {:?} want {:?}",
        path.join(" "),
        la.get(n).map(|s| s.trim()),
        lb.get(n).map(|s| s.trim())
    )
}

#[derive(Default)]
struct Tally {
    same: usize,
    id_case: usize,
    differ: usize,
    missing: usize,
    /// Differing items by their first differing field path (counted), with one example each.
    why: BTreeMap<String, (usize, String)>,
}

impl Tally {
    /// Compares `got` with the OVol's `want`; `cased` says the OVol's record was equal only once its ID was
    /// lowercased.
    fn compare<T: Codec + Debug>(&mut self, item: &str, got: &T, want: Option<&T>, cased: bool) {
        let Some(w) = want else {
            self.missing += 1;
            return;
        };
        if encode_blocks(got).ok() == encode_blocks(w).ok() {
            if cased {
                self.id_case += 1;
            } else {
                self.same += 1;
            }
            return;
        }
        self.differ += 1;
        let line = first_diff(&format!("{got:#?}"), &format!("{w:#?}"));
        let key = line
            .split(" | ")
            .next()
            .unwrap_or("")
            .split_once(": ")
            .map_or(String::new(), |x| x.1.to_string());
        let e = self.why.entry(key).or_insert((0, format!("{item}: {line}")));
        e.0 += 1;
    }

    fn report(&self, what: &str) -> String {
        let mut s = format!(
            "{what}: {} identical, {} identical but for an accepted difference, {} differing, {} not in the OVol\n",
            self.same, self.id_case, self.differ, self.missing
        );
        for (k, (n, ex)) in &self.why {
            s += &format!("  {n:5} differ first at [{k}], e.g. {ex}\n");
        }
        s
    }
}

/// An origin's inputs by name (the installer writes no SHA-256: the disc parts hold each file's).
fn inputs(o: &Origin) -> Vec<String> {
    o.inputs.iter().map(|i| i.name.clone()).collect()
}

#[test]
#[ignore = "needs a GT2 disc image and a converted OVol"]
fn data_records_match_the_converted_ovol() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let disc = parts::identity(&gt2).expect("disc identity");
    let decided = assets::repository_decided().expect("the game volume");
    let data = install::data(&gt2, &disc, &decided).expect("data records");
    let o = Ovol::open(&ovol_path()).expect("OVol");
    let mut out = format!(
        "disc {disc}: {} cars, {} courses, catalog {} car lines and {} course lines, {} notes\n",
        data.cars.len(),
        data.courses.len(),
        data.catalog.cars.len(),
        data.catalog.courses.len(),
        data.notes.len()
    );
    let filled = data.cars.iter().filter(|c| !c.title.is_empty()).count();
    out += &format!("cars filled from the car database: {filled}\n");
    // the descriptions (title_gt2::names): every field each source can give
    let count = |f: &dyn Fn(&Description) -> bool| data.cars.iter().filter(|c| f(&c.car.description)).count();
    let (named, maker, year, short, grade, variant) = (
        count(&|d| !d.names.is_empty()),
        count(&|d| d.maker.is_some()),
        count(&|d| d.year.is_some()),
        count(&|d| d.short_names.is_some()),
        count(&|d| d.grade.is_some()),
        count(&|d| d.variant_of.is_some()),
    );
    out += &format!(
        "descriptions: {named} named, {maker} with a maker, {year} with a year, {short} with a model, {grade} with a \
         grade, {variant} race bodies or versions\n"
    );
    let body_specs = data
        .cars
        .iter()
        .filter(|c| c.car.rows.iter().any(|r| r.table == "DbRacingModify"))
        .count();
    out += &format!("race bodies with a spec: {body_specs}\n");
    assert!(named >= 1090, "names: {named}");
    assert!(maker >= 1060, "makers: {maker}");
    assert!(short >= filled && grade >= filled / 2, "model {short}, grade {grade}");
    assert!(body_specs >= 420, "race body specs: {body_specs}");

    // cars: the data parts of Car, one by one
    let mut t: BTreeMap<&str, Tally> = BTreeMap::new();
    let mut origin_inputs = Tally::default();
    let mut origin_extra_db = 0;
    let mut ref_empty = 0;
    for c in &data.cars {
        let want: Option<Car> = record(&o, &c.car.id, Kind::Car);
        let w = want.as_ref();
        if w.is_some_and(|w| {
            encode_blocks(&w.description).ok() == encode_blocks(&Description::default()).ok()
                && encode_blocks(&w.spec).ok() == encode_blocks(&CarSpec::default()).ok()
                && w.rows.is_empty()
        }) {
            ref_empty += 1;
        }
        t.entry("car.description")
            .or_default()
            .compare(&c.code, &c.car.description, w.map(|w| &w.description), false);
        t.entry("car.spec")
            .or_default()
            .compare(&c.code, &c.car.spec, w.map(|w| &w.spec), false);
        t.entry("car.rows")
            .or_default()
            .compare(&c.code, &c.car.rows, w.map(|w| &w.rows), false);
        t.entry("car.tuning")
            .or_default()
            .compare(&c.code, &c.car.tuning, w.map(|w| &w.tuning), false);
        t.entry("car.engine_sound").or_default().compare(
            &c.code,
            &c.car.engine_sound,
            w.map(|w| &w.engine_sound),
            false,
        );
        let wo: Option<Origin> = record(&o, &c.car.id, Kind::Origin);
        // the model inputs: the converted OVol's are the same files; the game's own add the car database
        let mut got = inputs(&c.origin);
        if got.last().is_some_and(|x| x == install::CARDB_INPUT) {
            got.pop();
            origin_extra_db += 1;
        }
        origin_inputs.compare(&c.code, &got, wo.as_ref().map(inputs).as_ref(), false);
    }
    for (k, v) in &t {
        out += &v.report(k);
    }
    out += &format!("OVol cars with no description, spec or rows at all: {ref_empty}\n");
    out += &origin_inputs.report("car origin inputs (model files)");
    out += &format!("car origins naming the car database as well: {origin_extra_db}\n");

    // courses: physics (must match) and origin inputs
    let mut phys = Tally::default();
    let mut c_inputs = Tally::default();
    for c in &data.courses {
        let mut want: Option<Physics> = record(&o, &c.physics.id, Kind::Physics);
        let cased = want.as_mut().is_some_and(|w| {
            let l = w.id.to_ascii_lowercase();
            let x = w.id != l;
            w.id = l;
            x
        });
        phys.compare(&c.stem, &c.physics, want.as_ref(), cased);
        let wo: Option<Origin> = record(&o, &c.physics.id, Kind::Origin);
        c_inputs.compare(&c.stem, &inputs(&c.origin), wo.as_ref().map(inputs).as_ref(), false);
    }
    out += &phys.report("course physics (accepted: ID case)");
    out += &c_inputs.report("course origin inputs");

    // what the origins say besides their inputs
    if let (Some(c), Some(w)) = (
        data.cars.first(),
        data.cars
            .first()
            .and_then(|c| record::<Origin>(&o, &c.car.id, Kind::Origin)),
    ) {
        out += &format!(
            "car origin, ours: made_by {:?} found_on {:?} parts {}; OVol: made_by {:?} found_on {:?} parts {:?}\n",
            c.origin.made_by,
            c.origin.found_on,
            c.origin.parts.len(),
            w.made_by,
            w.found_on,
            w.parts.iter().map(|p| p.role.as_str()).collect::<Vec<_>>()
        );
    }

    // the catalog, line by line. Accepted: the OVol's IDs lowercased, and the region, which the OVol could
    // not know (its origins name a loose data folder, not a disc serial) taken from the game's own.
    let want_cat: Option<Catalog> = record(&o, CATALOG_ID, Kind::Catalog);
    let want_cat = want_cat.expect("the OVol's GT2 catalog");
    let wc: BTreeMap<String, CarLine> = want_cat
        .cars
        .iter()
        .map(|l| (l.id.to_ascii_lowercase(), l.clone()))
        .collect();
    let wk: BTreeMap<String, CourseLine> = want_cat
        .courses
        .iter()
        .map(|l| (l.id.to_ascii_lowercase(), l.clone()))
        .collect();
    let mut cars = Tally::default();
    for l in &data.catalog.cars {
        let w = wc.get(&l.id).cloned().map(|mut w| {
            let accepted = w.id != l.id || (w.source.region.is_none() && l.source.region.is_some());
            w.id = w.id.to_ascii_lowercase();
            if w.source.region.is_none() {
                w.source.region = l.source.region;
            }
            (w, accepted)
        });
        cars.compare(&l.id, l, w.as_ref().map(|x| &x.0), w.as_ref().is_some_and(|x| x.1));
    }
    let mut courses = Tally::default();
    for l in &data.catalog.courses {
        let w = wk.get(&l.id).cloned().map(|mut w| {
            let accepted = w.id != l.id || (w.source.region.is_none() && l.source.region.is_some());
            w.id = w.id.to_ascii_lowercase();
            if w.source.region.is_none() {
                w.source.region = l.source.region;
            }
            (w, accepted)
        });
        courses.compare(&l.id, l, w.as_ref().map(|x| &x.0), w.as_ref().is_some_and(|x| x.1));
    }
    out += &cars.report("catalog car lines (accepted: ID case, region)");
    out += &courses.report("catalog course lines (accepted: ID case, region)");

    // what the OVol holds that this disc's build does not
    let built_cars: BTreeSet<String> = data.cars.iter().map(|c| c.car.id.clone()).collect();
    let built_courses: BTreeSet<String> = data.courses.iter().map(|c| c.physics.id.clone()).collect();
    let not_cars: Vec<String> = ids(&o, Kind::Car).difference(&built_cars).cloned().collect();
    let aspec = not_cars.iter().filter(|i| i.ends_with("~aspec")).count();
    let other: Vec<&String> = not_cars.iter().filter(|i| !i.ends_with("~aspec")).collect();
    out += &format!(
        "OVol cars not built: {} (~aspec {aspec}, other {other:?})\n",
        not_cars.len()
    );
    let not_courses: Vec<String> = ids(&o, Kind::Physics).difference(&built_courses).cloned().collect();
    out += &format!("OVol courses not built: {not_courses:?}\n");
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for k in Kind::ALL {
        if !matches!(
            k,
            Kind::Car | Kind::Physics | Kind::Origin | Kind::Catalog | Kind::Source
        ) {
            let n = ids(&o, k).len();
            if n > 0 {
                kinds.insert(format!("{k:?}"), n);
            }
        }
    }
    out += &format!("OVol GT2 kinds step 3 does not build (drawing, step 4): {kinds:?}\n");
    for n in data.notes.iter().take(20) {
        out += &format!("note: {n}\n");
    }

    if let Some(p) = std::env::var_os("GT2_REPORT") {
        let mut full = out.clone();
        for n in &data.notes {
            full += &format!("note: {n}\n");
        }
        std::fs::write(p, full).expect("report");
    }
    println!("{out}");
    assert_eq!(phys.differ + phys.missing, 0, "physics differs\n{out}");
    assert_eq!(data.courses.len(), data.catalog.courses.len());
    assert_eq!(data.cars.len(), data.catalog.cars.len());
}
