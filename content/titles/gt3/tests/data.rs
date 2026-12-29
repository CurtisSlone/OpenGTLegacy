//! GT3's installer step 3 (data records) on the player's disc, compared with a converted OVol (run with `--ignored`;
//! needs the disc image and the OVol, both read only): `GT3_DISC` (the PAL image), `GT3_OVOL` (default
//! `~/.cache/gt-legacy/ovol-v2-1203b`), `GT3_REPORT` (a file for the full report).
//!
//! `cargo test --release -p title-gt3 --test data -- --ignored --nocapture`

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::decode_blocks;
use title_disc::image::Image;
use ovol::io::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use title_gt3::parts;
use title_gt3::vol::Gt3Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT3_DISC")
        .map(PathBuf::from)
        .expect("set GT3_DISC to the disc image")
}

fn reference() -> Volume {
    let root = std::env::var_os("GT3_OVOL")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol-v2-1203b"));
    Volume::open(&root.join("gt3")).expect("the converted OVol's GT3 volume")
}

/// A record's pretty `Debug` text as `path = value` leaves (list items numbered, `Some(..)` see-through, `None` a
/// leaf), for a field-level comparison.
fn leaves(debug: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    // (path, next item number when a list, a `Some(` whose one item takes the path itself)
    let mut stack: Vec<(String, usize, bool)> = vec![(String::new(), 0, false)];
    for l in debug.lines() {
        let t = l.trim().trim_end_matches(',');
        if t.starts_with(['}', ')', ']']) {
            stack.pop();
            continue;
        }
        let top = stack.last_mut().expect("stack");
        let (path, value) = match t.split_once(": ") {
            Some((n, v)) if !n.contains(['(', '{', '[', '"', ' ']) => (format!("{}.{n}", top.0), v),
            _ if top.2 => (top.0.clone(), t),
            _ => {
                top.1 += 1;
                (format!("{}.{}", top.0, top.1 - 1), t)
            }
        };
        if value.ends_with(['{', '(', '[']) {
            stack.push((path, 0, value == "Some("));
        } else {
            out.insert(path, value.to_string());
        }
    }
    out
}

/// Field-level tallies of built records against the reference's.
#[derive(Default)]
struct Fields {
    same: BTreeMap<String, usize>,
    differ: BTreeMap<String, usize>,
    /// The first differing pair per path (the game's own, the reference's).
    example: BTreeMap<String, (String, String)>,
    ours: BTreeMap<String, usize>,
    theirs: BTreeMap<String, usize>,
}

impl Fields {
    /// Compares two records' leaves; returns whether every leaf is the same.
    fn add(&mut self, got: &str, want: &str) -> bool {
        let (g, w) = (leaves(got), leaves(want));
        let general = |p: &str| {
            p.split('.')
                .map(|s| if s.parse::<usize>().is_ok() { "*" } else { s })
                .collect::<Vec<_>>()
                .join(".")
        };
        let mut all = true;
        for (p, v) in &g {
            let k = general(p);
            match w.get(p).map(String::as_str) {
                Some(x) if x == v => *self.same.entry(k).or_default() += 1,
                Some("None" | "[]") if v != "None" => {
                    all = false;
                    *self.ours.entry(k).or_default() += 1;
                }
                Some(_) if v == "None" || v == "[]" => {
                    all = false;
                    *self.theirs.entry(k).or_default() += 1;
                }
                Some(x) => {
                    all = false;
                    self.example
                        .entry(k.clone())
                        .or_insert_with(|| (v.clone(), x.to_string()));
                    *self.differ.entry(k).or_default() += 1;
                }
                None => {
                    all = false;
                    *self.ours.entry(k).or_default() += 1;
                }
            }
        }
        for p in w.keys().filter(|p| !g.contains_key(*p)) {
            all = false;
            *self.theirs.entry(general(p)).or_default() += 1;
        }
        all
    }

    fn report(&self, what: &str) -> String {
        let line = |m: &BTreeMap<String, usize>, how: &str| -> String {
            m.iter()
                .map(|(k, n)| format!("  {what} {how:<15} {n:5} {k}\n"))
                .collect()
        };
        let mut s: String = self
            .differ
            .iter()
            .map(|(k, n)| {
                let (a, b) = &self.example[k];
                format!(
                    "  {what} {:<15} {n:5} {k} (first: ours {a}, the reference {b})\n",
                    "differs"
                )
            })
            .collect();
        s += &line(&self.ours, "ours only");
        s += &line(&self.theirs, "reference only");
        s += &line(&self.same, "same");
        let always = self.same.keys().filter(|k| !self.differ.contains_key(*k)).count();
        s += &format!("  {what}: {always} leaf paths the same wherever both have them\n");
        s
    }
}

fn record<T: ovol::format::codec::Codec>(v: &Volume, id: &str, kind: Kind) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    let u = v.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

/// Step 3: every data record the GT3 readers build (car spec and description, course head fields, the catalog)
/// against the reference's, field by field. A report, not an equality gate: it fails when a reader errors or a
/// built car or course is not in the reference. `GT3_REPORT`: a file for the full report.
#[test]
#[ignore = "needs a GT3 disc image and a converted OVol"]
fn step3_data_against_the_converted_ovol() {
    use ovol::models::records::car::Car;
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};
    use ovol::models::records::course::Course;
    use title_gt3::data;
    use title_gt3::vol::Inflated;

    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let files = Inflated(&gt3);
    let v = reference();
    let mut report = String::new();

    let dbs = data::paramdbs(&files).expect("paramdbs");
    for d in &dbs {
        let bad = d.labels().filter(|(n, id)| data::label_id(n) != *id).count();
        assert_eq!(bad, 0, "{}: labels whose id is not their hash", d.name);
    }
    report += &format!(
        "paramdbs: {:?}\n",
        dbs.iter().map(|d| (d.name, d.db.cars.len())).collect::<Vec<_>>()
    );
    let models = parts::cars(&gt3);
    let mut cars = Vec::new();
    let (mut spec_f, mut desc_f) = (Fields::default(), Fields::default());
    let (mut spec_same, mut desc_same, mut no_row) = (0, 0, Vec::new());
    let mut from: BTreeMap<&str, usize> = BTreeMap::new();
    for m in &models {
        let Some(c) = data::car(&dbs, m).unwrap_or_else(|e| panic!("{}", e.0)) else {
            no_row.push(m.clone());
            continue;
        };
        *from.entry(c.from.0).or_default() += 1;
        let r: Car = record(&v, &c.id, Kind::Car).unwrap_or_else(|| panic!("{}: not in the reference", c.id));
        spec_same += usize::from(spec_f.add(&format!("{:#?}", c.spec), &format!("{:#?}", r.spec)));
        desc_same += usize::from(desc_f.add(&format!("{:#?}", c.description), &format!("{:#?}", r.description)));
        cars.push(c);
    }
    report += &format!(
        "cars: {} on the disc, {} built {from:?}, no paramdb row: {no_row:?}\n  spec identical: {spec_same}, description identical: {desc_same}\n",
        models.len(),
        cars.len()
    );
    for m in &no_row {
        let r: Option<Car> = record(&v, &data::car_id(m), Kind::Car);
        report += &format!(
            "  {m}: the reference's mass {:?}, power {:?}, names {:?}\n",
            r.as_ref().and_then(|c| c.spec.body.mass_kg),
            r.as_ref().and_then(|c| c.spec.engine.rated.power_w),
            r.as_ref().map(|c| &c.description.names)
        );
    }
    report += &spec_f.report("spec");
    report += &desc_f.report("description");
    // the descriptions: every built car named (US English first), with its maker where the row names one
    let count = |f: &dyn Fn(&data::CarData) -> bool| cars.iter().filter(|c| f(c)).count();
    let us_first = count(&|c| c.description.names.first().is_some_and(|n| n.0 == "en-US"));
    let (named, maker, year, price) = (
        count(&|c| !c.description.names.is_empty()),
        count(&|c| c.description.maker.is_some()),
        count(&|c| c.description.year.is_some()),
        count(&|c| c.description.price.is_some()),
    );
    report += &format!(
        "descriptions: {named} named ({us_first} US English first), {maker} with a maker, {year} with a year, \
         {price} with a price\n"
    );
    assert_eq!(named, cars.len(), "every built car named");
    assert!(maker + 10 >= cars.len(), "makers: {maker}");
    assert_eq!(price, cars.len(), "every built car priced");

    let mut courses = Vec::new();
    let (mut len_same, mut len_differ) = (0, Vec::new());
    for name in parts::courses(&gt3) {
        let c = data::course(&files, &name).unwrap_or_else(|e| panic!("{}", e.0));
        let r: Course = record(&v, &c.id, Kind::Course).unwrap_or_else(|| panic!("{}: not in the reference", c.id));
        if c.length_m.map(f64::to_bits) == r.length_m.map(f64::to_bits) {
            len_same += 1;
        } else {
            len_differ.push(format!("{} {:?} / {:?}", c.id, c.length_m, r.length_m));
        }
        courses.push((c, data::CourseFacts::default()));
    }
    report += &format!(
        "courses: {} built (the route length only); length_m same: {len_same}, differs: {}\n",
        courses.len(),
        len_differ.len()
    );
    for l in &len_differ {
        report += &format!("  length_m {l}\n");
    }

    let serial = parts::serial(&gt3);
    let cat = data::catalog(&serial, &cars, &courses);
    let r: Catalog = record(&v, CATALOG_ID, Kind::Catalog).expect("the reference's catalog");
    let mut cf = Fields::default();
    let theirs: BTreeMap<&str, String> = r.cars.iter().map(|l| (l.id.as_str(), format!("{l:#?}"))).collect();
    let car_lines: usize = cat
        .cars
        .iter()
        .map(|l| usize::from(cf.add(&format!("{l:#?}"), theirs.get(l.id.as_str()).map_or("", String::as_str))))
        .sum();
    let mut kf = Fields::default();
    let theirs: BTreeMap<&str, String> = r.courses.iter().map(|l| (l.id.as_str(), format!("{l:#?}"))).collect();
    let course_lines: usize = cat
        .courses
        .iter()
        .map(|l| usize::from(kf.add(&format!("{l:#?}"), theirs.get(l.id.as_str()).map_or("", String::as_str))))
        .sum();
    report += &format!(
        "catalog: {} car lines ({car_lines} identical; the reference {}), {} course lines ({course_lines} identical; the reference {})\n",
        cat.cars.len(),
        r.cars.len(),
        cat.courses.len(),
        r.courses.len()
    );
    report += &cf.report("car line");
    report += &kf.report("course line");

    if let Some(p) = std::env::var_os("GT3_REPORT") {
        std::fs::write(p, &report).expect("report");
    }
    println!("{report}");
}
