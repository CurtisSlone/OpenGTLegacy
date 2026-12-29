//! GT3's data records built from the disc, as far as the title's readers go: each car's spec and
//! description (the paramdb fills of [`crate::rows`]), each course's head fields the course layouts fill (its route
//! length), and the catalog lines made from them. Course names are read by [`crate::names`].
//!
//! A car is a nonempty `cars/day/<model>` file ([`crate::parts::cars`]); its paramdb rows are found from the model
//! code: the code's label id is the racing-modify row's model (+24), whose car (+8) is the car row. The PAL disc
//! holds three paramdbs; the European one (`_eu`) is searched first, then the base and the US copies (some model
//! codes are in one only).

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::{Error, sha256};
use title_disc::disc::DiscFiles;
use ovol::models::records::car::{CarFacts, Description};
use ovol::models::records::catalog::{CarLine, Catalog, CourseLayout, CourseLine, Region, SourceFacts};
use ovol::models::records::course::{Course, Ground, Physics};
use ovol::models::records::model::RowRef;
use ovol::models::records::paths::Sink;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;

use crate::draw::view::Axle;
use crate::rows::{self, Database};

/// The racing-modify table (one row per car: +8 the car, +24 the body model code).
pub const MODIFY_TABLE: usize = 5;

/// The paramdbs in the order a car is looked up: (suffix, paramdb, label index, label strings).
pub const DATABASES: [(&str, &str, &str, &str); 3] = [
    (
        "eu",
        "database/paramdb_eu.db",
        "database/.id_db_idx_eu.db",
        "database/.id_db_str_eu.db",
    ),
    (
        "base",
        "database/paramdb.db",
        "database/.id_db_idx.db",
        "database/.id_db_str.db",
    ),
    (
        "us",
        "database/paramdb_us.db",
        "database/.id_db_idx_us.db",
        "database/.id_db_str_us.db",
    ),
];

/// Each paramdb's display strings (`paramunistr<region>.db`, which the car row's name, suffix, short name and maker
/// index) and the language its names are in: the US and PAL English names, and the base
/// (Japanese edition's) file, whose +228 / +230 are the Japanese edition's short names in Latin letters and whose
/// +256 / +258 are 0.
pub const UNISTR: [(&str, &str, &str); 3] = [
    ("us", "database/paramunistr_us.db", "en-US"),
    ("eu", "database/paramunistr_eu.db", "en-GB"),
    ("base", "database/paramunistr.db", "ja"),
];

/// Maker names whose maker id is not their folded spelling.
const MAKER_IDS: [(&str, &str); 1] = [("tommy-kaira", "tommykaira")];

/// A maker's display name (`Alfa Romeo`, `Citro\u{eb}n`, `Mine's`) as its id (`alfa-romeo`, `citroen`, `mines`):
/// lowercase, accents and apostrophes dropped, other runs of non-letters one `-`. None for `-` (no maker).
pub fn maker_id(name: &str) -> Option<String> {
    let mut id = String::new();
    for c in name.chars() {
        let c = match c {
            '\u{e0}'..='\u{e5}' | '\u{c0}'..='\u{c5}' => 'a',
            '\u{e8}'..='\u{eb}' | '\u{c8}'..='\u{cb}' => 'e',
            '\u{ec}'..='\u{ef}' | '\u{cc}'..='\u{cf}' => 'i',
            '\u{f2}'..='\u{f6}' | '\u{d2}'..='\u{d6}' => 'o',
            '\u{f9}'..='\u{fc}' | '\u{d9}'..='\u{dc}' => 'u',
            '\'' => continue,
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    let id = id.trim_end_matches('-').to_string();
    let id = MAKER_IDS
        .iter()
        .find(|(from, _)| *from == id)
        .map_or(id, |(_, to)| to.to_string());
    (!id.is_empty()).then_some(id)
}

/// One paramdb with the joins a model code needs.
pub struct Paramdb {
    /// Its suffix (`eu`, `base`, `us`).
    pub name: &'static str,
    /// Its rows.
    pub db: Database,
    /// Label id by label.
    ids: BTreeMap<String, u64>,
    /// Labels by id.
    labels: BTreeMap<u64, String>,
    /// The racing-modify rows' (model, car) ids.
    modify: Vec<(u64, u64)>,
    /// Every table as stored: (its index word, row size, rows back to back).
    raw: Vec<(u16, usize, Vec<u8>)>,
    /// Its display strings (`paramunistr<region>.db`) as stored; empty when the disc has none.
    pub unistr: Vec<Vec<u8>>,
}

/// A car row and its stock part rows by table.
type Stock<'a> = (&'a [u8], BTreeMap<usize, &'a [u8]>);

/// The car row's offsets naming its stock parts, and their tables.
pub const SLOTS: [(usize, usize); 26] = [
    (8, 0),
    (16, 1),
    (24, 2),
    (32, 3),
    (40, 4),
    (48, 5),
    (56, 6),
    (64, 7),
    (72, 8),
    (80, 9),
    (88, 10),
    (96, 11),
    (104, 12),
    (112, 13),
    (120, 14),
    (128, 15),
    (136, 16),
    (144, 21),
    (152, 17),
    (160, 18),
    (168, 19),
    (176, 20),
    (184, 28),
    (192, 29),
    (200, 22),
    (208, 23),
];

/// A label's id as the game hashes it: the byte sum's low 16 bits, then per byte rotate left 7 and
/// add. For a code the label tables do not list (3 of the PAL disc's car model codes).
pub fn label_id(name: &str) -> u64 {
    let sum = name.bytes().map(u64::from).sum::<u64>() & 0xFFFF;
    name.bytes()
        .fold(sum, |v, b| v.rotate_left(7).wrapping_add(u64::from(b)))
}

fn u64_at(r: &[u8], o: usize) -> Option<u64> {
    r.get(o..o + 8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes)
}

/// Table `i`'s index word (`GTDT` +6).
fn table_index(paramdb: &[u8], i: usize) -> Option<u16> {
    let w = |o: usize| {
        paramdb
            .get(o..o + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
    };
    let start = w(8)? as usize + w(16 + 4 * i)? as usize;
    paramdb
        .get(start + 6..start + 8)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}

impl Paramdb {
    /// Reads one paramdb and its label tables.
    pub fn read(name: &'static str, paramdb: &[u8], idx: &[u8], strings: &[u8]) -> Result<Paramdb, Error> {
        let db = rows::database(paramdb, idx, strings)?;
        let labels = rows::labels(idx, strings)?;
        let ids = labels.iter().map(|(k, v)| (v.clone(), *k)).collect();
        let tabs = rows::tables(paramdb)?;
        let (_, size, b) = tabs
            .get(MODIFY_TABLE)
            .copied()
            .ok_or_else(|| Error(format!("paramdb {name}: no table {MODIFY_TABLE}")))?;
        let modify = b
            .chunks(size.max(1))
            .filter_map(|r| Some((u64_at(r, 24)?, u64_at(r, 8)?)))
            .collect();
        let raw = tabs
            .iter()
            .map(|&(i, size, rows)| (table_index(paramdb, i).unwrap_or(0), size, rows.to_vec()))
            .collect();
        Ok(Paramdb {
            name,
            db,
            ids,
            labels,
            modify,
            raw,
            unistr: Vec::new(),
        })
    }

    /// The paramdb's file name (`paramdb_eu.db`).
    pub fn file(&self) -> String {
        DATABASES
            .iter()
            .find(|d| d.0 == self.name)
            .map_or_else(String::new, |d| d.1.trim_start_matches("database/").to_string())
    }

    fn rows(&self, t: usize) -> impl Iterator<Item = &[u8]> {
        self.raw
            .get(t)
            .into_iter()
            .flat_map(|(_, size, b)| b.chunks((*size).max(1)))
    }

    /// The first row of table `t` whose id (+0) is `id`.
    fn find_row(&self, t: usize, id: u64) -> Option<&[u8]> {
        self.rows(t).find(|r| u64_at(r, 0) == Some(id))
    }

    /// The car's id for a model code with a label: the racing-modify row's car, or the car row named so.
    pub fn car_of_model(&self, model: &str) -> Option<u64> {
        let mid = *self.ids.get(model)?;
        if let Some(r) = self.rows(MODIFY_TABLE).find(|r| u64_at(r, 24) == Some(mid)) {
            return u64_at(r, 8);
        }
        self.rows(rows::CAR_TABLE)
            .any(|r| u64_at(r, 0) == Some(mid))
            .then_some(mid)
    }

    /// The car row and its stock part rows by table.
    fn stock(&self, cid: u64) -> Option<Stock<'_>> {
        let base = self.find_row(rows::CAR_TABLE, cid)?;
        let mut stock = BTreeMap::new();
        for (o, t) in SLOTS {
            match u64_at(base, o) {
                Some(0) | None => {}
                Some(id) => {
                    if let Some(r) = self.find_row(t, id) {
                        stock.insert(t, r);
                    }
                }
            }
        }
        Some((base, stock))
    }

    /// The wheels' places from the car's stock rows (None: a part missing): z = -+ the wheelbase / 2 (chassis
    /// +24, mm), x = the tread / 2 (racing modify +50 front, +52 rear) and the hub's inset per side (+61, +62, s8
    /// mm: the hub at (tread - 2 inset) / 2), the radius from the tire size (+8 rim
    /// inches, +9 aspect / 5, +10 width / 5 mm: `rim_in x 0.0254 / 2 + width x aspect`), each rounded to a micrometer.
    pub fn axles(&self, model: &str) -> Option<(Axle, Axle)> {
        let cid = self.car_of_model(model)?;
        let (_, stock) = self.stock(cid)?;
        let u16f = |t: usize, o: usize| {
            stock
                .get(&t)
                .and_then(|r| r.get(o..o + 2))
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
        };
        let r6 = |v: f64| (v * 1e6).round() / 1e6;
        let inset = |o: usize| {
            stock
                .get(&5)
                .and_then(|r| r.get(o))
                .map(|&b| r6(f64::from(i8::from_le_bytes([b])) / 1000.0) as f32)
        };
        let wheel = |t: usize, track: Option<u16>, inset: Option<f32>, z_sign: f64| -> Option<Axle> {
            let r = stock.get(&t)?;
            let sz = self.find_row(25, u64_at(r, 24)?)?;
            let (rim_in, aspect, width_mm) = (
                f64::from(*sz.get(8)?),
                f64::from(*sz.get(9)?) * 5.0,
                f64::from(*sz.get(10)?) * 5.0,
            );
            let rim_r = rim_in * 0.0254 / 2.0;
            let radius = rim_r + width_mm / 1000.0 * aspect / 100.0;
            let wb = f64::from(u16f(3, 24)?) / 1000.0;
            let z = r6(z_sign * wb / 2.0) as f32;
            Some(Axle {
                z: if z_sign < 0.0 { -z.abs() } else { z.abs() },
                x: (r6(f64::from(track?) / 2000.0) as f32).abs(),
                inset: inset?,
                radius: r6(radius) as f32,
                rim_radius: r6(rim_r) as f32,
                width: r6(width_mm / 1000.0) as f32,
            })
        };
        Some((
            wheel(28, u16f(5, 50), inset(61), -1.0)?,
            wheel(29, u16f(5, 52), inset(62), 1.0)?,
        ))
    }

    /// The stock ride height of a model code's car (meters): suspension (table 18) +84, u16 mm, the front default GT3
    /// reads for both axles: the drawing seats the body at it ([`crate::draw::view::seat`]).
    pub fn ride_height(&self, model: &str) -> Option<f32> {
        let (_, stock) = self.stock(self.car_of_model(model)?)?;
        let b = stock.get(&18)?.get(84..86)?;
        Some(f32::from(u16::from_le_bytes([b[0], b[1]])) / 1000.0)
    }

    /// The car's rows as references (D35a): its own rows (an id at +0, or at +8 in a part table), the stock rows the
    /// car row names and the tire sizes the tire rows name, by table and row order; each with the SHA-256 of its
    /// bytes, the table named by its index word.
    pub fn row_refs(&self, model: &str) -> Vec<RowRef> {
        let Some(cid) = self.car_of_model(model) else {
            return Vec::new();
        };
        if self.stock(cid).is_none() {
            return Vec::new();
        }
        let mut pick: BTreeSet<(usize, usize)> = BTreeSet::new();
        for (t, (_, size, b)) in self.raw.iter().enumerate() {
            for (k, r) in b.chunks((*size).max(1)).enumerate() {
                if r.len() >= 16 && (u64_at(r, 0) == Some(cid) || (t <= 29 && u64_at(r, 8) == Some(cid))) {
                    pick.insert((t, k));
                }
            }
        }
        for _ in 0..2 {
            let mut more = Vec::new();
            for &(t, k) in &pick {
                let Some(r) = self.rows(t).nth(k) else { continue };
                let refs: Vec<(usize, usize)> = match t {
                    rows::CAR_TABLE => SLOTS.to_vec(),
                    28 | 29 => vec![(24, 25)],
                    _ => Vec::new(),
                };
                for (o, tt) in refs {
                    let Some(id) = u64_at(r, o) else { continue };
                    if let Some(kk) = self.rows(tt).position(|x| u64_at(x, 0) == Some(id)) {
                        more.push((tt, kk));
                    }
                }
            }
            pick.extend(more);
        }
        let file = self.file();
        pick.iter()
            .filter_map(|&(t, k)| {
                let r = self.rows(t).nth(k)?;
                let index = self.raw.get(t)?.0;
                Some(RowRef {
                    file: file.clone(),
                    table: index.to_string(),
                    row: None,
                    sha: Some(sha256(r)),
                })
            })
            .collect()
    }

    /// The car row's label for a model code (`am0006`), or for a car label itself.
    pub fn car_label(&self, model: &str) -> Option<String> {
        let mid = self.ids.get(model).copied().unwrap_or_else(|| label_id(model));
        if let Some((_, car)) = self.modify.iter().find(|(m, _)| *m == mid) {
            // (rows::database names a car row with no label by its id in hex)
            let l = self.labels.get(car).cloned().unwrap_or_else(|| format!("{car:016x}"));
            return self.db.cars.contains_key(&l).then_some(l);
        }
        self.db.cars.contains_key(model).then(|| model.to_string())
    }

    /// Every label with its id, for checking [`label_id`].
    pub fn labels(&self) -> impl Iterator<Item = (&String, u64)> {
        self.ids.iter().map(|(k, v)| (k, *v))
    }
}

/// Every paramdb the disc holds, in lookup order, each with its display strings when the disc has them (`files`
/// serves gzip members inflated: [`crate::vol::Inflated`]).
pub fn paramdbs(files: &dyn DiscFiles) -> Result<Vec<Paramdb>, Error> {
    let get = |p: &str| files.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
    DATABASES
        .iter()
        .filter(|(_, p, _, _)| files.size(p).is_some())
        .map(|(n, p, i, s)| {
            let mut db = Paramdb::read(n, &get(p)?, &get(i)?, &get(s)?)?;
            if let Some((_, u, _)) = UNISTR.iter().find(|u| u.0 == *n)
                && let Some(b) = files.file(u)
            {
                db.unistr = rows::stdb(&b).map_err(|e| Error(format!("{u}: {}", e.0)))?;
            }
            Ok(db)
        })
        .collect()
}

/// A display string of `p` by the index a car row's title value holds (None: index 0, which no name uses, a
/// blank, or text [`rows::text`] does not read).
fn unistr(p: &Paramdb, title: &BTreeMap<String, Value>, field: &str) -> Option<String> {
    let Some(Value::Int(i)) = title.get(&format!("paramdb.car.{field}")) else {
        return None;
    };
    let i = usize::try_from(*i).ok().filter(|i| *i != 0)?;
    let s = rows::text(p.unistr.get(i)?)?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// A name and its suffix as shown (`Zonda C12S`, `Skyline GT-R` `V-spec(R34)`).
fn joined(name: Option<String>, suffix: Option<&String>) -> Option<String> {
    match (name, suffix) {
        (Some(n), Some(s)) => Some(format!("{n} {s}")),
        (n, _) => n,
    }
}

/// Fills a car's names, short names, grade (the suffix) and maker from the display strings of every paramdb that
/// holds the car (US English first: [`UNISTR`]); the maker from `first`'s row (the paramdb the spec came from).
/// Returns the display string files read, as the origins name them.
pub fn describe(dbs: &[Paramdb], model: &str, first: &str, d: &mut Description) -> Vec<&'static str> {
    let mut read = Vec::new();
    let (mut names, mut short, mut grade) = (Vec::new(), Vec::new(), Vec::new());
    for (db, file, lang) in UNISTR {
        let Some(p) = dbs.iter().find(|p| p.name == db && !p.unistr.is_empty()) else {
            continue;
        };
        let Some(label) = p.car_label(model) else { continue };
        let (mut s, mut x) = (CarSpec::default(), Description::default());
        let Ok(title) = rows::fill_car(&p.db, &label, &mut s, &mut x) else {
            continue;
        };
        read.push(file);
        let suffix = unistr(p, &title, "name2");
        if let Some(n) = joined(unistr(p, &title, "name"), suffix.as_ref()) {
            names.push((lang.to_string(), n));
        }
        if let Some(g) = suffix {
            grade.push((lang.to_string(), g));
        }
        if let Some(n) = joined(unistr(p, &title, "name_uk"), unistr(p, &title, "name2_uk").as_ref()) {
            short.push((lang.to_string(), n));
        }
        if p.name == first {
            d.maker = unistr(p, &title, "maker_name").and_then(|m| maker_id(&m));
        }
    }
    d.names = names;
    d.short_names = (!short.is_empty()).then_some(short);
    d.grade = (!grade.is_empty()).then_some(grade);
    read
}

/// A car's content ID (`gt3-am0006`).
pub fn car_id(model: &str) -> String {
    format!("gt3-{}", model.to_ascii_lowercase())
}

/// A course's content ID: its file name lowercase, other characters `-` (`L_akasaka1` -> `gt3-l-akasaka1`).
pub fn course_id(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("gt3-{}", s.trim_matches('-'))
}

/// A car's data as the readers build it.
#[derive(Clone, Debug)]
pub struct CarData {
    /// The content ID.
    pub id: String,
    /// The paramdb it was read from and its car row's label.
    pub from: (&'static str, String),
    /// The spec.
    pub spec: CarSpec,
    /// The description.
    pub description: Description,
    /// The title facts (the race body).
    pub facts: Option<CarFacts>,
    /// The display string files its names came from, as the origins name them.
    pub names_from: Vec<&'static str>,
    /// Its engine sound id (`Gt3Engine.sound_id`, CARSOUND); None: no row.
    pub sound_set: Option<u32>,
}

/// The title value holding a car's engine sound id (layout `Gt3Engine.json`).
pub const SOUND_SET_TITLE: &str = "paramdb.engine.sound_id";

/// A car's spec and description from the first paramdb that has its model code (None: none has it).
pub fn car(dbs: &[Paramdb], model: &str) -> Result<Option<CarData>, Error> {
    for p in dbs {
        let Some(label) = p.car_label(model) else { continue };
        let (mut spec, mut description) = (CarSpec::default(), Description::default());
        let (title, facts) = rows::fill_car_facts(&p.db, &label, &mut spec, &mut description)
            .map_err(|e| Error(format!("{model} ({} {label}): {}", p.name, e.0)))?;
        let names_from = describe(dbs, model, p.name, &mut description);
        return Ok(Some(CarData {
            id: car_id(model),
            from: (p.name, label),
            spec,
            description,
            facts: (facts != CarFacts::default()).then_some(facts),
            names_from,
            sound_set: match title.get(SOUND_SET_TITLE) {
                Some(ovol::models::records::value::Value::Int(n)) => u32::try_from(*n).ok(),
                _ => None,
            },
        }));
    }
    Ok(None)
}

/// An empty course head and physics for `id`, for the course fill.
pub fn empty_course(id: &str) -> (Course, Physics) {
    let course = Course {
        id: id.to_string(),
        names: Vec::new(),
        length_m: None,
        cells: Vec::new(),
        materials: Vec::new(),
        shared: Vec::new(),
        resident: Vec::new(),
        lods: Vec::new(),
        scene: None,
        lighting: None,
        exposure: None,
        time: None,
        look: None,
        resident_draw: Vec::new(),
        sky_light: None,
    };
    let physics = Physics {
        id: id.to_string(),
        length_m: 0.0,
        length_raw: 0,
        unit_m: 0.0,
        road_points: Vec::new(),
        road_tris: Vec::new(),
        road_surface: Vec::new(),
        road_flags: Vec::new(),
        road_section: Vec::new(),
        walls: Vec::new(),
        sections: Vec::new(),
        timing: Vec::new(),
        grid: Vec::new(),
        starts: Vec::new(),
        grid_unit_m: 0.0,
        grid_heading_raw: 0,
        ai_lines: Vec::new(),
        surfaces: None,
        route_marks: None,
        pit_lines: None,
        ai_file: None,
        sector_sets: Vec::new(),
        road_shade: Vec::new(),
        snow: false,
    };
    (course, physics)
}

/// A course's head as the course layouts fill it from its GTRW runway (`courses/EU/<name>`; today its route
/// length only). `files` serves gzip members inflated.
pub fn course(files: &dyn DiscFiles, name: &str) -> Result<Course, Error> {
    let id = course_id(name);
    let (mut c, mut p) = empty_course(&id);
    let roots = rows::course_roots(files, &[format!("courses/EU/{name}")])?;
    let mut sink = Sink::course(&mut c, &mut p);
    crate::layouts::fill_in_files(&roots, &Default::default(), &mut sink)
        .map_err(|e| Error(format!("{name}: {}", e.0)))?;
    drop(sink);
    Ok(c)
}

/// The ground covering the most road area, counting only proved surface codes: the code with the most triangle
/// area, then its ground when the course's surface table marks it proved (None: no table, no road, or the code is
/// not proved). The rule GT4's installer and the earlier port's converter use.
pub fn main_ground(p: &Physics) -> Option<Ground> {
    let t = p.surfaces.as_ref()?;
    let mut area: BTreeMap<u8, f64> = BTreeMap::new();
    for (tri, code) in p.road_tris.iter().zip(&p.road_surface) {
        let v = |i: u32| p.road_points.get(i as usize).map(|x| x.map(f64::from));
        let (Some(a), Some(b), Some(c)) = (v(tri[0]), v(tri[1]), v(tri[2])) else {
            continue;
        };
        let (u, w) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let x = [
            u[1] * w[2] - u[2] * w[1],
            u[2] * w[0] - u[0] * w[2],
            u[0] * w[1] - u[1] * w[0],
        ];
        *area.entry(*code).or_default() += (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
    }
    let (code, _) = area.into_iter().max_by(|x, y| x.1.total_cmp(&y.1))?;
    t.codes.iter().find(|c| c.code == code && c.proved).map(|c| c.ground)
}

/// A course's catalog facts beside its head: the main ground ([`main_ground`]) and the course it runs in reverse
/// (`crate::names::reverse_of`, as a content ID). None where the physics was not built or the disc does not say.
/// The layout stays None: no GT3 file read here marks a course point to point, and the route's shape does not tell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseFacts {
    /// The main ground.
    pub surface: Option<Ground>,
    /// Circuit or point to point (None from the disc: the installer sets it from GT3's insert facts).
    pub layout: Option<CourseLayout>,
    /// The course this one runs in reverse (content ID).
    pub reverse_of: Option<String>,
}

impl CourseFacts {
    /// Course file `name`'s facts from its physics (`codes`: every course file on the disc).
    pub fn of(p: &Physics, name: &str, codes: &[String]) -> CourseFacts {
        CourseFacts {
            surface: main_ground(p),
            layout: None,
            reverse_of: crate::names::reverse_of(name, codes).map(|f| course_id(&f)),
        }
    }
}

/// The catalog from the built cars and courses (`serial`: the disc's, for the region); each course with its facts
/// ([`CourseFacts`]).
pub fn catalog(serial: &str, cars: &[CarData], courses: &[(Course, CourseFacts)]) -> Catalog {
    let source = |id: &str| SourceFacts {
        edition_of: id.split_once('~').map(|(a, _)| a.to_string()),
        region: Region::of_serial(serial),
    };
    let mut c = Catalog {
        cars: cars
            .iter()
            .map(|c| CarLine {
                id: c.id.clone(),
                description: c.description.clone(),
                power_w: c.spec.engine.rated.power_w,
                torque_nm: c.spec.engine.rated.torque_nm,
                mass_kg: c.spec.body.mass_kg,
                length_m: c.spec.body.length_m,
                displacement_cc: c.spec.engine.rated.displacement_cc,
                layout: c.spec.drivetrain.layout,
                source: source(&c.id),
            })
            .collect(),
        courses: courses
            .iter()
            .map(|(c, f)| CourseLine {
                id: c.id.clone(),
                names: c.names.clone(),
                length_m: c.length_m,
                layout: f.layout,
                surface: f.surface,
                reverse_of: f.reverse_of.clone(),
                source: source(&c.id),
            })
            .collect(),
    };
    c.cars.sort_by(|a, b| a.id.cmp(&b.id));
    c.courses.sort_by(|a, b| a.id.cmp(&b.id));
    c
}

/// The wheels' places of a model code from the first paramdb that has the car (None: none has it, or a part row
/// is missing; the 3 model codes with no label get none).
pub fn axles(dbs: &[Paramdb], model: &str) -> Option<(Axle, Axle)> {
    let p = dbs
        .iter()
        .find(|p| p.car_of_model(model).and_then(|c| p.stock(c)).is_some())?;
    p.axles(model)
}

/// The stock ride height of a model code from the first paramdb that has the car ([`Paramdb::ride_height`]).
pub fn ride_height(dbs: &[Paramdb], model: &str) -> Option<f32> {
    dbs.iter()
        .find(|p| p.car_of_model(model).and_then(|c| p.stock(c)).is_some())?
        .ride_height(model)
}

/// The car's row references from the first paramdb that has the car.
pub fn row_refs(dbs: &[Paramdb], model: &str) -> Vec<RowRef> {
    dbs.iter()
        .find(|p| p.car_of_model(model).and_then(|c| p.stock(c)).is_some())
        .map(|p| p.row_refs(model))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
