//! GT2's content records from the disc.
//!
//! * Step 3 ([`data`]): each car's description and spec filled from the car database ([`crate::rows`]) and its
//!   names, maker, model, grade, year and kind from the disc's name files ([`crate::names`]), each
//!   course's physics ([`crate::course`]), an [`Origin`] per item, and the volume's [`Catalog`] built from those
//!   records. A car built here holds an empty [`Visual`].
//! * Step 4 ([`whole`]): the volume's base records ([`base`]: the reflection maps `gt2-env` and the install's
//!   origin `gt2-install`), then each car and course whole, as the installer writes it: the car with its `visual`
//!   ([`crate::draw::car`]) and its [`TexSet`], the course with its head, texture set and cells
//!   ([`crate::course::head`]) next to its physics, each with its [`Origin`] naming every file its build reads; then
//!   the catalog of what was built. An item whose data or drawing does not build is left out (noted), so no record
//!   with an empty `visual` reaches an OVol.
//!
//! What no reader builds yet: course names (`.crsinfo`), events and licenses
//! (decoded by a Python pass only), and the car identity parts.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::codec::{Codec, encode_blocks};
use ovol::format::{Error, sha256};
use ovol::insert::{Decided, Entry, Field, Inserts};
use title_disc::disc::DiscFiles;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::{Car, Description, MeshSet, Visual};
use ovol::models::records::catalog::{
    CATALOG_FILE, CATALOG_ID, CarLine, Catalog, CourseLayout, CourseLine, Region, SourceFacts,
};
use ovol::models::records::course::{Cell, Course, Physics};
use ovol::models::records::engine_sound::{self, EngineSound};
use ovol::models::records::event;
use ovol::models::records::gt2_classic::{self, Gt2Classic};
use ovol::models::records::model::{Names, RowRef, SoundRef};
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::spec::CarSpec;
use ovol::models::records::texture::{GT2_WHEELS_ID, Pixels, TexSet, Texture};
use ovol::models::records::ui2d::Ui2d;
use ovol::models::records::used_lots::{self, UsedLots};
use ovol::models::records::value::Value;

use crate::draw::car::{self as draw_car, codes};
use crate::draw::tim;
use crate::layouts::DbCar;
use crate::{career, classic, colors, course, gz, menuart, names, parts, rows, shop, sound, ui2d, usedcar, wheels};

/// The installer's item step, as each item's origin names it.
pub const TOOL: &str = "ovol-install gt2items";
/// Its version: another version makes the items stale. 2: each item written whole, with its drawing records (step 4).
/// 3: car names, makers, model, grade, year and kind (`crate::names`). 4: the insert facts applied last
/// (`assets/insert/gt2.yaml`: makers the car database does not give). 5: wheels at the garage's menu x, tires
/// black seen from outside. 6: GT2's classic race data: the program tables
/// `gt2-classic` in `classic.ovf` and each course's classic block (a `Gt2Classic` record in the course's file).
/// 7: Gt2Classic version 2: the car database's rows (`gt2-classic-cars`) and the 60 license demos
/// (`gt2-classic-demos`), both in `classic.ovf`. 8: Gt2Classic version 3: the event records of GT Mode, the
/// license tests and Arcade (`gt2-classic-event-rules`) and the car models' box facts (in `gt2-classic-cars`).
/// 9: each road triangle's shade (`Physics.road_shade`, SHADEDATA) from the face's shade class.
/// 10: the engine sound sets as `EngineSound` records in `sound.ovf` (CARSOUND, `crate::sound`), and each car's
/// `engine_sound` naming its set (the car database's `DbEngine.sound_set`).
/// 11: Gt2Classic version 4 (the field): the opponent car records and the pick tables (in
/// `gt2-classic-event-rules`), the Arcade database's part rows and every car's colors (in `gt2-classic-cars`).
/// 12: the parts shop (A1, A2): each car with a database row gets `description.price` (GT2's
/// car price, written explicitly; the `DbCar` layout's `price` path already filled it) and `tuning` (one
/// `PartOption` per shop item, 50: kind, stage, price and offered as GT2's shop finds them, `crate::shop`; no
/// effects, no stock list), and the install writes GT2's part kinds (`PartKinds`, ID `part-kinds`) into the `meta`
/// volume ([`part_kinds`]).
/// 13: the used-car lots (A3: `UsedLots`, ID `gt2-used-lots`, in `base.ovf`), each paint's code letter (`Paint.code`)
/// and the names of the cars with one paint (A4).
/// 14: each paint's color chip (`Car.paint_swatches`, A4).
/// 15: GT Mode's events, the license tests and the licenses as `Event` and `License` records in `career.ovf` (A5,
/// `crate::career`).
/// 16: the rally events' ghosts: the developer's runs as `gt2-rally-ghosts` in `classic.ovf` (a `Gt2Classic` record's
/// `demos` part) and, in each rally's `Event` record, the car it is driven in (`opponents` and the `ghost_*` values).
/// 17: the wheels GT2's shops sell: their pictures as `gt2-wheels`, a `TexSet` in `base.ovf` ([`crate::wheels`]).
/// 18: Gt2Classic version 5: Arcade Mode's course lists (in `gt2-classic-event-rules`).
pub const VERSION: u32 = 18;
/// The step that makes the menu art record, as its origin names it.
pub const MENU_TOOL: &str = "ovol-install gt2menu";
/// Its version: another version makes the record stale. 2: GT2's Arcade Mode art (`crate::arcadeart`: row panels,
/// maker logos, drive badges, car name logos, course maps). 3: the tune shop's photos and category icons, for GT Auto
/// (`shop.*`).
pub const MENU_VERSION: u32 = 3;

/// The car database as the origins and row references name it (inflated, as stored gzipped at [`rows::CARDB`]).
pub const CARDB_INPUT: &str = "carparam/usa_gtmode_data.dat";

/// One car's data records.
pub struct CarData {
    /// The car's code on the disc.
    pub code: String,
    /// The car: description, spec and row references filled; `visual` empty (step 4).
    pub car: Car,
    /// Where it came from.
    pub origin: Origin,
    /// The title's own values the fill gave (`title.<...>` paths), empty when the car has no database row.
    pub title: BTreeMap<String, Value>,
    /// Its engine sound set (`DbEngine.sound_set` of its row, or of its road car's row for a race body); None: no
    /// row.
    pub sound_set: Option<u32>,
}

/// One course's data records.
pub struct CourseData {
    /// The course's stem on the disc.
    pub stem: String,
    /// Its physics.
    pub physics: Physics,
    /// Where it came from.
    pub origin: Origin,
    /// Its names, layout and reverse from the `.crsinfo`.
    pub facts: CourseFacts,
    /// Its classic block; None when the `.crsinfo` has no row for it.
    pub classic: Option<Gt2Classic>,
}

/// Every data record step 3 builds from one disc.
pub struct DataRecords {
    /// The cars, by code.
    pub cars: Vec<CarData>,
    /// The courses, by stem.
    pub courses: Vec<CourseData>,
    /// The volume's catalog, built from the records above.
    pub catalog: Catalog,
    /// What was left out or left empty, one line each.
    pub notes: Vec<String>,
}

/// GT2's part kinds (`PartKinds`, [`shop::part_kinds`]) and their origin: made by the item step, found on the disc
/// `identity`, from the car database the shop reads.
pub fn part_kinds(identity: &str) -> (ovol::models::records::meta::PartKinds, Origin) {
    let origin = Origin {
        made_by: vec![step()],
        inputs: vec![input(CARDB_INPUT)],
        parts: Vec::new(),
        found_on: vec![Found {
            disc: identity.to_string(),
            code: ovol::models::records::meta::PART_KINDS_ID.to_string(),
        }],
    };
    (shop::part_kinds(), origin)
}

/// A visual with nothing in it: the drawing comes with step 4.
pub fn empty_visual() -> Visual {
    Visual {
        lods: Vec::new(),
        body: MeshSet::default(),
        paints: Vec::new(),
        wheels: Vec::new(),
        lights: Vec::new(),
        night: None,
        placement: None,
    }
}

pub(crate) fn step() -> Step {
    Step {
        tool: Tool {
            name: TOOL.into(),
            version: Some(VERSION),
        },
        settings: Vec::new(),
    }
}

/// An origin input: by name only (the installers write no SHA-256; the disc parts' source entries hold each file's).
pub(crate) fn input(name: &str) -> Input {
    Input {
        name: name.to_string(),
        sha: None,
    }
}

/// The fields GT2's facts may set (v1: cars' makers and notes).
pub const INSERT_FIELDS: [Field; 2] = [Field::Maker, Field::Note];

/// GT2's insert facts (`assets/insert/gt2.yaml` in the `game` volume) for `cars` (the car content IDs on the
/// disc), only [`INSERT_FIELDS`] (an error names the file and line), and a line for each fact about a car the disc
/// does not have.
pub fn inserts(decided: &Decided, cars: &[String]) -> Result<(Inserts, Vec<String>), Error> {
    let mut ins = decided.inserts("gt2")?;
    ins.only(&INSERT_FIELDS)?;
    let gone = ins.keep_known(|id| cars.iter().any(|c| c == id));
    Ok((ins, gone))
}

/// A disc file inflated when it is gzip (`path` as stored).
pub(crate) fn inflated(disc: &dyn DiscFiles, path: &str) -> Result<Option<Vec<u8>>, Error> {
    disc.file(path)
        .map(|d| gz::maybe_gunzip(d).map_err(|e| Error(format!("{path}: {}", e.0))))
        .transpose()
}

/// What describes the cars beyond their own rows: the disc's names ([`names::CarNames`]) and each model family's
/// maker (the first four characters of a code, when all the family's database rows name one maker).
pub struct Describe {
    /// The names.
    pub names: names::CarNames,
    /// The maker id per model family, None when the family's rows disagree.
    pub families: BTreeMap<String, Option<String>>,
    /// Where each car's maker came from, counted.
    pub makers_from: BTreeMap<names::MakerFrom, usize>,
    /// The parts shop on the car database's rows (A2).
    pub shop: shop::Shop,
}

impl Describe {
    /// Reads the names and the families' makers from the disc and its car database; `decided` names the makers.
    pub fn open(disc: &dyn DiscFiles, db: &rows::Database, decided: &Decided) -> Result<Describe, Error> {
        let makers = names::MakerNames::of(decided);
        let mut families: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (key, row) in &db.cars {
            let maker = DbCar::read(row).map_err(|e| Error(e.0))?.maker;
            let maker = makers.of_byte(maker).map(str::to_string);
            let family: String = rows::car_code(*key).chars().take(4).collect();
            families
                .entry(family)
                .and_modify(|m| {
                    if *m != maker {
                        *m = None;
                    }
                })
                .or_insert(maker);
        }
        Ok(Describe {
            names: names::CarNames::open(disc, makers)?,
            families,
            makers_from: BTreeMap::new(),
            shop: shop::Shop::new(&db.typed),
        })
    }
}

/// Car `code`'s data records. `db` is the disc's car database. A car with a database row gets its spec and
/// description from it; every car gets its names and what the disc says about a model with no row
/// ([`names::describe`]); a car with no row keeps an empty spec (noted).
pub fn car(
    disc: &dyn DiscFiles,
    db: &rows::Database,
    describe: &mut Describe,
    identity: &str,
    code: &str,
    notes: &mut Vec<String>,
) -> Result<CarData, Error> {
    let id = format!("gt2-{}", code.to_ascii_lowercase());
    let mut inputs = Vec::new();
    for ext in ["cdo", "cdp", "cno", "cnp"] {
        if inflated(disc, &format!("carobj/{code}.{ext}.gz"))?.is_some() {
            inputs.push(input(&format!("carobj/{code}.{ext}")));
        }
    }
    let (mut spec, mut description) = (CarSpec::default(), Description::default());
    let mut title = BTreeMap::new();
    let mut row_refs = Vec::new();
    let mut tuning = None;
    let row = rows::car_key(code).and_then(|k| db.cars.get(&k));
    // a race body with no row: its road car's row with the body's racing modification fitted
    let mut body_of = None;
    match row {
        Some(r) => {
            title = rows::fill_car(db, code, &mut spec, &mut description)?;
            // A1: GT2's car price (`DbCar` +0x44, credits); A2: GT2's shop items on this car
            let head = DbCar::read(r).map_err(|e| Error(format!("{code}: {}", e.0)))?;
            description.price = u32::try_from(head.price).ok();
            tuning = Some(describe.shop.tuning(head.id));
            inputs.push(input(CARDB_INPUT));
            row_refs.push(RowRef {
                file: CARDB_INPUT.into(),
                table: "DbCar".into(),
                row: None,
                sha: Some(sha256(r)),
            });
        }
        None => match rows::race_body(db, code)? {
            Some(body) => {
                let mut d = Description::default();
                let road_title = rows::fill_race_body(db, &body, &mut spec, &mut d)?;
                inputs.push(input(CARDB_INPUT));
                row_refs.push(RowRef {
                    file: CARDB_INPUT.into(),
                    table: "DbCar".into(),
                    row: None,
                    sha: Some(sha256(&body.road_row)),
                });
                row_refs.push(RowRef {
                    file: CARDB_INPUT.into(),
                    table: "DbRacingModify".into(),
                    row: u32::try_from(body.index).ok(),
                    sha: Some(sha256(&body.row)),
                });
                body_of = Some((body.road.clone(), road_title));
            }
            None => {
                // a race model whose road car (the same code ending `n`) has a row but no racing modification
                // names it: described as that car's race version, no spec
                let road = format!("{}n", code.get(..4).unwrap_or_default());
                let has_road = code.len() == 5
                    && code.ends_with('r')
                    && rows::car_key(&road).is_some_and(|k| db.cars.contains_key(&k));
                if has_road {
                    let (mut s, mut d) = (CarSpec::default(), Description::default());
                    body_of = Some((road.clone(), rows::fill_car(db, &road, &mut s, &mut d)?));
                    inputs.push(input(CARDB_INPUT));
                }
                notes.push(format!(
                    "car {code}: no car database row and no racing modification names it: spec left empty{}",
                    if has_road {
                        format!("; described as the race version of {road}")
                    } else {
                        String::new()
                    }
                ));
            }
        },
    }
    let set_of = |t: &BTreeMap<String, Value>| match t.get(SOUND_SET_TITLE) {
        Some(Value::Int(n)) => u32::try_from(*n).ok(),
        _ => None,
    };
    let sound_set = set_of(&title).or_else(|| body_of.as_ref().and_then(|(_, t)| set_of(t)));
    let family = |c: &str| describe.families.get(c.get(..4).unwrap_or_default()).cloned().flatten();
    let (from, strings) = names::describe(
        &describe.names,
        code,
        &title,
        body_of.as_ref().map(|(r, t)| (r.as_str(), t)),
        &family,
        &mut description,
    );
    *describe.makers_from.entry(from).or_default() += 1;
    if strings {
        inputs.push(input(names::STRINGS));
    }
    inputs.extend(describe.names.files.iter().map(|f| input(f)));
    let origin = Origin {
        made_by: vec![step()],
        inputs,
        parts: Vec::new(),
        found_on: vec![Found {
            disc: identity.to_string(),
            code: code.to_string(),
        }],
    };
    let car = Car {
        id,
        description,
        spec,
        rows: row_refs,
        tuning,
        engine_sound: None,
        visual: empty_visual(),
        paint_lighting: None,
        draw: None,
        facts: None,
        paint_swatches: None,
    };
    Ok(CarData {
        code: code.to_string(),
        car,
        origin,
        title,
        sound_set,
    })
}

/// Course `stem`'s data records: its physics from the `.tro`, its origin naming the `.tro` and `.trp`.
pub fn course(disc: &dyn DiscFiles, identity: &str, stem: &str) -> Result<CourseData, Error> {
    let tro_bytes = course::file(disc, stem, "tro")?;
    let tro = course::tro::Tro::parse(&tro_bytes).map_err(|e| Error(format!("{stem}: {}", e.0)))?;
    let id = course::id(stem);
    let physics = course::physics::physics(&id, &tro);
    let origin = Origin {
        made_by: vec![step()],
        inputs: vec![
            input(&format!("crsobj/{stem}.tro")),
            input(&format!("crsobj/{stem}.trp")),
        ],
        parts: Vec::new(),
        found_on: vec![Found {
            disc: identity.to_string(),
            code: stem.to_string(),
        }],
    };
    let table = course::names::CrsTable::read(disc)?;
    let facts = CourseFacts::of(&table, stem, &course::stems(disc));
    let classic = classic::course_record(&table, stem, &id, &tro)
        .map_err(|e| Error(format!("{stem}: classic block: {}", e.0)))?;
    Ok(CourseData {
        stem: stem.to_string(),
        physics,
        origin,
        facts,
        classic,
    })
}

fn facts(id: &str, origin: &Origin) -> SourceFacts {
    SourceFacts {
        edition_of: id.split_once('~').map(|(a, _)| a.to_string()),
        region: origin.found_on.first().and_then(|f| Region::of_serial(&f.disc)),
    }
}

/// A car's catalog line.
pub fn car_line(car: &Car, origin: &Origin) -> CarLine {
    let s = &car.spec;
    CarLine {
        id: car.id.clone(),
        description: car.description.clone(),
        power_w: s.engine.rated.power_w,
        torque_nm: s.engine.rated.torque_nm,
        mass_kg: s.body.mass_kg,
        length_m: s.body.length_m,
        displacement_cc: s.engine.rated.displacement_cc,
        layout: s.drivetrain.layout,
        source: facts(&car.id, origin),
    }
}

/// A course's names, layout and the course it reverses, from the disc's `.crsinfo` (course::names).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseFacts {
    /// The display name (US English).
    pub names: Names,
    /// Point to point by flag 0x20, else a circuit (None: no `.crsinfo` row).
    pub layout: Option<CourseLayout>,
    /// The course this one runs in reverse (content ID).
    pub reverse_of: Option<String>,
}

impl CourseFacts {
    /// Course `stem`'s facts from table `t` (`stems`: every course stem on the disc).
    pub fn of(t: &course::names::CrsTable, stem: &str, stems: &[String]) -> CourseFacts {
        CourseFacts {
            names: t.names(stem),
            layout: t.layout(stem),
            reverse_of: t.reverse_of(stem, stems).map(|s| course::id(&s)),
        }
    }
}

/// A course's catalog line: its names, layout and reverse from the `.crsinfo` ([`CourseFacts`]); its
/// `surface` comes from the physics' surface table, which GT2's physics does not hold yet.
pub fn course_line(physics: &Physics, origin: &Origin, f: &CourseFacts) -> CourseLine {
    CourseLine {
        id: physics.id.clone(),
        names: f.names.clone(),
        length_m: Some(physics.length_m),
        layout: f.layout,
        surface: None,
        reverse_of: f.reverse_of.clone(),
        source: facts(&physics.id, origin),
    }
}

/// A catalog of the given lines, sorted by content ID.
pub fn catalog_of(mut cars: Vec<CarLine>, mut courses: Vec<CourseLine>) -> Catalog {
    cars.sort_by(|a, b| a.id.cmp(&b.id));
    courses.sort_by(|a, b| a.id.cmp(&b.id));
    Catalog { cars, courses }
}

/// The catalog of the built records: a line per car and per course, sorted by content ID.
pub fn catalog(cars: &[CarData], courses: &[CourseData]) -> Catalog {
    catalog_of(
        cars.iter().map(|i| car_line(&i.car, &i.origin)).collect(),
        courses
            .iter()
            .map(|i| course_line(&i.physics, &i.origin, &i.facts))
            .collect(),
    )
}

/// Every data record of the disc (`identity`: its identity, `crate::parts::identity`; `decided` names the makers). A
/// car or course that fails to build is left out and noted; the car database failing to open is an error.
pub fn data(disc: &dyn DiscFiles, identity: &str, decided: &Decided) -> Result<DataRecords, Error> {
    let mut notes = Vec::new();
    let db_bytes = inflated(disc, rows::CARDB)?.ok_or_else(|| Error(format!("{}: not in this image", rows::CARDB)))?;
    let db = rows::database(&db_bytes)?;
    let mut describe = Describe::open(disc, &db, decided)?;
    let mut cars = Vec::new();
    for code in codes(disc) {
        match car(disc, &db, &mut describe, identity, &code, &mut notes) {
            Ok(c) => cars.push(c),
            Err(e) => notes.push(format!("car {code}: left out: {}", e.0)),
        }
    }
    let mut courses = Vec::new();
    for stem in course::stems(disc) {
        match course(disc, identity, &stem) {
            Ok(c) => courses.push(c),
            Err(e) => notes.push(format!("course {stem}: left out: {}", e.0)),
        }
    }
    let catalog = catalog(&cars, &courses);
    Ok(DataRecords {
        cars,
        courses,
        catalog,
        notes,
    })
}

/// A car written whole (step 4).
pub struct WholeCar {
    /// The car's code on the disc.
    pub code: String,
    /// The car: its data (step 3) and its `visual`.
    pub car: Car,
    /// The textures its visual draws with.
    pub textures: TexSet,
    /// Where it came from.
    pub origin: Origin,
}

/// A course written whole (step 4).
pub struct WholeCourse {
    /// The course's stem on the disc.
    pub stem: String,
    /// Its head.
    pub course: Course,
    /// The textures its head and cells draw with.
    pub textures: TexSet,
    /// Its cells, each keyed by its own index.
    pub cells: Vec<Cell>,
    /// Its physics.
    pub physics: Physics,
    /// Its map (`/crsmap/<stem>.tim.gz`), keyed by the course's ID; None: the disc has none.
    pub minimap: Option<Ui2d>,
    /// Its classic block, keyed by the course's ID; None: the `.crsinfo` has no row for it.
    pub classic: Option<Gt2Classic>,
    /// Where it came from.
    pub origin: Origin,
}

/// The title's 2D art written whole.
pub struct WholeUi2d {
    /// The art.
    pub ui2d: Ui2d,
    /// Where it came from: the files [`crate::ui2d::build`] reads.
    pub origin: Origin,
}

/// GT2's classic data of `classic.ovf` written whole: the program tables, the car rows and the license demos,
/// each a record and its origin under its own content ID.
pub struct WholeClassic {
    /// The records with their origins (where each came from: the executable and the race overlay, the car
    /// database, the demo files).
    pub parts: Vec<(Gt2Classic, Origin)>,
}

/// The career records of `career.ovf` (A5): the events and licenses, and the origin each gets (under its own ID).
pub struct WholeCareer {
    pub records: career::CareerRecords,
    pub origin: Origin,
    /// The disc's identity.
    pub identity: String,
}

/// The ID `career.ovf` is named by in the installer's output.
pub const CAREER_ID: &str = "gt2-events";

/// The engine sound sets of `sound.ovf` written whole (CARSOUND), each record with its origin (the banks it names).
pub struct WholeSound {
    pub sets: Vec<(EngineSound, Origin)>,
}

/// The ID `sound.ovf` is named by in the installer's output (its first set's ID).
pub const SOUND_ID: &str = "gt2-engine";

/// The title value holding a car's engine sound set (`DbEngine.sound_set`, layout `DbEngine.json`).
pub const SOUND_SET_TITLE: &str = "cardb.db_engine.sound_set";

/// The base records' content IDs and their file.
pub const ENV_ID: &str = "gt2-env";
/// The install's own origin.
pub const INSTALL_ID: &str = "gt2-install";
/// The file holding them.
pub const BASE_FILE: &str = "base.ovf";

/// The volume's base records (not items): what every item of the volume draws or is checked with.
pub struct Base {
    /// The car reflection maps of each light set, `crstim.arc` elements 3 (day), 4 (dusk), 5 (night): a car's
    /// record holds its own day and night maps; the renderer takes the course's set's map from here.
    pub env: TexSet,
    /// The install's provenance: made by the installer's disc and item steps, its inputs the files the disc's
    /// identity is made from (by name), found on that disc.
    pub install: Origin,
    /// The used-car lots (`gt2-used-lots`) and their origin; None when the disc's files do not read ([`whole`] notes
    /// it).
    pub lots: Option<(UsedLots, Origin)>,
    /// The shop wheels' pictures (`gt2-wheels`) and their origin; None when they do not read ([`whole`] notes it).
    pub wheels: Option<(TexSet, Origin)>,
}

/// The reflection maps' names by element.
fn light_set(element: usize) -> &'static str {
    match element {
        4 => "dusk",
        5 => "night",
        _ => "day",
    }
}

/// The volume's base records from the disc (`identity`: its identity, `crate::parts::identity`).
pub fn base(disc: &dyn DiscFiles, identity: &str) -> Result<Base, Error> {
    let arc = disc
        .file("crstim.arc")
        .ok_or_else(|| Error("crstim.arc: not in this image".into()))?;
    let tims = tim::gt_arc(&arc)?;
    let mut textures = Vec::new();
    for e in 3..6 {
        let t = tims
            .get(e)
            .ok_or_else(|| Error(format!("crstim.arc: no element {e}")))?;
        let rgba = t.rgba();
        let (w, h) = (t.width, t.height);
        let pixels = draw_car::fold(w, h, 1, |_, x, y| {
            let o = ((y * w + x) * 4) as usize;
            [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
        })
        .unwrap_or_else(|| Pixels::Rgba8(rgba.clone()));
        textures.push(Texture {
            name: format!("reflection {e} ({})", light_set(e)),
            width: w,
            height: h,
            mips: false,
            pixels,
        });
    }
    let install = Origin {
        made_by: vec![
            Step {
                tool: Tool {
                    name: parts::TOOL.into(),
                    version: Some(parts::VERSION),
                },
                settings: Vec::new(),
            },
            step(),
        ],
        inputs: vec![input("SYSTEM.CNF"), input("vol/index.bin"), input("vol/directory.bin")],
        parts: Vec::new(),
        found_on: vec![Found {
            disc: identity.to_string(),
            code: crate::vol::VOL.to_string(),
        }],
    };
    Ok(Base {
        env: TexSet { textures },
        install,
        lots: None,
        wheels: None,
    })
}

/// The used-car lots from the disc, and a line for each car left out.
fn used_lots(disc: &dyn DiscFiles) -> Result<(UsedLots, Vec<String>), Error> {
    usedcar::Lots::open(disc)?.record(&colors::DealerColors::open(disc)?)
}

/// One content file step 4 writes.
pub enum Whole {
    Base(Box<Base>),
    Ui2d(Box<WholeUi2d>),
    /// The menu art: `gt2-menu`, a Ui2d record and its origin, in `menu.ovf`.
    Menu(Box<WholeUi2d>),
    /// GT2's classic data: `gt2-classic`, `gt2-classic-cars` and `gt2-classic-demos`, each a `Gt2Classic`
    /// record and its origin, in `classic.ovf`.
    Classic(Box<WholeClassic>),
    /// The events and licenses (A5): each an `Event` or `License` record and its origin, in `career.ovf`.
    Career(Box<WholeCareer>),
    /// The engine sound sets (CARSOUND): each an `EngineSound` record and its origin, in `sound.ovf`.
    Sound(Box<WholeSound>),
    Car(Box<WholeCar>),
    Course(Box<WholeCourse>),
    Catalog(Catalog),
}

/// An encoded record: (content ID, kind, sub, bytes).
pub use title_disc::edition::Encoded;

pub(crate) fn enc<T: Codec>(kind: Kind, sub: u32, v: &T, id: &str) -> Result<Encoded, Error> {
    encode_blocks(v)
        .map(|d| (id.to_string(), kind, sub, d))
        .map_err(|e| Error(format!("{id}: {kind:?} {sub}: {}", e.0)))
}

impl Whole {
    /// The content ID its records are keyed by (the base file: its first record's).
    pub fn id(&self) -> &str {
        match self {
            Whole::Base(_) => ENV_ID,
            Whole::Ui2d(u) | Whole::Menu(u) => &u.ui2d.id,
            Whole::Classic(_) => gt2_classic::TABLES_ID,
            Whole::Career(_) => CAREER_ID,
            Whole::Sound(_) => SOUND_ID,
            Whole::Car(c) => &c.car.id,
            Whole::Course(c) => &c.physics.id,
            Whole::Catalog(_) => CATALOG_ID,
        }
    }

    /// Its content file, relative to the volume.
    pub fn path(&self) -> String {
        match self {
            Whole::Base(_) => BASE_FILE.to_string(),
            Whole::Ui2d(_) => ui2d::FILE.to_string(),
            Whole::Menu(_) => ovol::models::records::ui2d::MENU_FILE.to_string(),
            Whole::Classic(_) => gt2_classic::FILE.to_string(),
            Whole::Career(_) => event::FILE.to_string(),
            Whole::Sound(_) => engine_sound::FILE.to_string(),
            Whole::Car(c) => format!("cars/{}.ovf", c.car.id),
            Whole::Course(c) => format!("courses/{}.ovf", c.physics.id),
            Whole::Catalog(_) => CATALOG_FILE.to_string(),
        }
    }

    /// Its records, encoded. A course's cells are at their index; every other record at sub 0.
    pub fn records(&self) -> Result<Vec<Encoded>, Error> {
        let id = self.id();
        match self {
            Whole::Base(b) => {
                let mut v = vec![
                    enc(Kind::TexSet, 0, &b.env, ENV_ID)?,
                    enc(Kind::Origin, 0, &b.install, INSTALL_ID)?,
                ];
                if let Some((lots, origin)) = &b.lots {
                    v.push(enc(Kind::UsedLots, 0, lots, used_lots::GT2_ID)?);
                    v.push(enc(Kind::Origin, 0, origin, used_lots::GT2_ID)?);
                }
                if let Some((wheels, origin)) = &b.wheels {
                    v.push(enc(Kind::TexSet, 0, wheels, GT2_WHEELS_ID)?);
                    v.push(enc(Kind::Origin, 0, origin, GT2_WHEELS_ID)?);
                }
                Ok(v)
            }
            Whole::Ui2d(u) | Whole::Menu(u) => Ok(vec![
                enc(Kind::Ui2d, 0, &u.ui2d, id)?,
                enc(Kind::Origin, 0, &u.origin, id)?,
            ]),
            Whole::Classic(c) => {
                let mut v = Vec::new();
                for (k, origin) in &c.parts {
                    v.push(enc(Kind::Gt2Classic, 0, k, &k.id)?);
                    v.push(enc(Kind::Origin, 0, origin, &k.id)?);
                }
                Ok(v)
            }
            Whole::Career(w) => {
                let mut v = Vec::new();
                let origin = |id: &str| Origin {
                    found_on: vec![Found {
                        disc: w.identity.clone(),
                        code: id.to_string(),
                    }],
                    ..w.origin.clone()
                };
                for e in &w.records.events {
                    v.push(enc(Kind::Event, 0, e, &e.id)?);
                    v.push(enc(Kind::Origin, 0, &origin(&e.id), &e.id)?);
                }
                for l in &w.records.licenses {
                    v.push(enc(Kind::License, 0, l, &l.id)?);
                    v.push(enc(Kind::Origin, 0, &origin(&l.id), &l.id)?);
                }
                Ok(v)
            }
            Whole::Sound(w) => {
                let mut v = Vec::new();
                for (es, origin) in &w.sets {
                    v.push(enc(Kind::EngineSound, 0, es, &es.id)?);
                    v.push(enc(Kind::Origin, 0, origin, &es.id)?);
                }
                Ok(v)
            }
            Whole::Car(c) => Ok(vec![
                enc(Kind::Car, 0, &c.car, id)?,
                enc(Kind::TexSet, 0, &c.textures, id)?,
                enc(Kind::Origin, 0, &c.origin, id)?,
            ]),
            Whole::Course(c) => {
                let mut v = vec![
                    enc(Kind::Course, 0, &c.course, id)?,
                    enc(Kind::TexSet, 0, &c.textures, id)?,
                    enc(Kind::Physics, 0, &c.physics, id)?,
                    enc(Kind::Origin, 0, &c.origin, id)?,
                ];
                if let Some(m) = &c.minimap {
                    v.push(enc(Kind::Ui2d, 0, m, id)?);
                }
                if let Some(k) = &c.classic {
                    v.push(enc(Kind::Gt2Classic, 0, k, id)?);
                }
                for cell in &c.cells {
                    v.push(enc(Kind::Cell, cell.index, cell, id)?);
                }
                Ok(v)
            }
            Whole::Catalog(cat) => Ok(vec![enc(Kind::Catalog, 0, cat, id)?]),
        }
    }
}

/// A car built whole ([`whole_car`]) and what there is to say about it.
pub struct BuiltCar {
    /// The car, its textures and its origin.
    pub whole: WholeCar,
    /// It has a row of its own in the car database.
    pub filled: bool,
    /// Its paints named from the disc's paint names.
    pub paints_named: usize,
    /// Insertion file entries applied.
    pub inserted: usize,
    /// Its engine sound set's number, when its rows name one (on the disc or not).
    pub sound_set: Option<u32>,
    /// One line each.
    pub notes: Vec<String>,
}

/// Car `code` whole: its data ([`car`]) and its drawing, its engine sound (`sound_ids`: the record of each set the
/// install holds), its paints' names and chips, then the insertion entries for it (`ins`). An error names the car and
/// says which half did not build.
#[allow(clippy::too_many_arguments)]
pub fn whole_car(
    disc: &dyn DiscFiles,
    db: &rows::Database,
    describe: &mut Describe,
    identity: &str,
    code: &str,
    shared: &draw_car::Shared,
    sound_ids: &BTreeMap<u32, String>,
    ins: &Inserts,
) -> Result<BuiltCar, Error> {
    let mut notes = Vec::new();
    let item = car(disc, db, describe, identity, code, &mut notes)
        .map_err(|e| Error(format!("car {code}: data: {}", e.0)))?;
    let drawing =
        draw_car::car(disc, shared, code).map_err(|e| Error(format!("car {code}: drawing: {}", e.0)))?;
    let CarData {
        code,
        mut car,
        mut origin,
        title,
        sound_set,
    } = item;
    car.visual = drawing.visual;
    // its engine sound: the set its engine row names, when the disc has it
    if let Some(n) = sound_set {
        match sound_ids.get(&n) {
            Some(id) => {
                car.engine_sound = Some(SoundRef {
                    part: id.clone(),
                    file: 0,
                });
            }
            None => notes.push(format!("car {code}: engine sound set {n} not on the disc")),
        }
    }
    let key = rows::car_key(&code);
    let paints_named = key.map_or(0, |k| describe.names.name_paints(k, &mut car.visual.paints));
    car.paint_swatches = key.and_then(|k| describe.names.paint_swatches(k, &car.visual.paints));
    if paints_named > 0 {
        origin
            .inputs
            .extend(describe.names.paint_files.iter().map(|f| input(f)));
    }
    origin.inputs.extend(shared.inputs.iter().cloned());
    // the insert facts, the car's last step (maker: the description; note: the origin only)
    let applied: Vec<&Entry> = ins.of(&car.id).collect();
    for e in &applied {
        if e.field == Field::Maker {
            car.description.maker = Some(e.value.clone());
        }
        notes.push(format!(
            "car {code}: {} = {} ({})",
            e.field.name(),
            e.value,
            ins.mark(e)
        ));
    }
    origin.made_by.extend(ins.step(&applied));
    Ok(BuiltCar {
        filled: !title.is_empty(),
        paints_named,
        inserted: applied.len(),
        sound_set,
        notes,
        whole: WholeCar {
            code,
            car,
            textures: drawing.textures,
            origin,
        },
    })
}

/// What [`whole`] built and left out.
#[derive(Debug, Default)]
pub struct WholeSummary {
    /// Cars written whole.
    pub cars: usize,
    /// Of those, cars filled from the car database.
    pub cars_filled: usize,
    /// Of those, race bodies filled as their road car with the body's racing modification.
    pub race_bodies: usize,
    /// The cars' paints, and of those the ones named from `.carcolor` / `.cclatain`.
    pub paints: usize,
    /// See `paints`.
    pub paints_named: usize,
    /// Of those, race models described as their road car's race version with no spec (no racing modification
    /// names them).
    pub race_versions: usize,
    /// Of those, cars with a name.
    pub cars_named: usize,
    /// Insert facts applied (`assets/insert/gt2.yaml`).
    pub inserted: usize,
    /// Where the cars' makers came from (maker ids), counted.
    pub makers_from: BTreeMap<names::MakerFrom, usize>,
    /// Courses written whole.
    pub courses: usize,
    /// Of those, courses written with their map (a Ui2d record).
    pub minimaps: usize,
    /// Whether the title's 2D art (`gt2-ui2d`) was written.
    pub ui2d: bool,
    /// Whether the menu art (`gt2-menu`) was written.
    pub menu: bool,
    /// Whether the classic program tables (`gt2-classic`) were written.
    pub classic_tables: bool,
    /// The car database's rows written as `gt2-classic-cars`: the car rows (`DbCar`) counted.
    pub classic_cars: usize,
    /// The license demos written as `gt2-classic-demos`.
    pub classic_demos: usize,
    /// The rally ghosts written as `gt2-rally-ghosts`.
    pub rally_ghosts: usize,
    /// The car models' box facts written beside the car rows (version 3).
    pub classic_models: usize,
    /// The cars written with a color chip for every paint (A4).
    pub cars_with_chips: usize,
    /// The used-car lots written (`gt2-used-lots`, A3), the cars they name and their rows.
    pub used_lots: usize,
    pub used_cars: usize,
    pub used_rows: usize,
    /// The shop wheels' pictures written (`gt2-wheels`).
    pub wheels: usize,
    /// The event records written as `gt2-classic-event-rules` (version 3).
    pub classic_events: usize,
    /// The `Event` records (GT Mode's events and the license tests) and `License` records written (A5).
    pub events: usize,
    pub licenses: usize,
    /// Of the courses, those written with their classic block.
    pub classic_courses: usize,
    /// Engine sound sets written (`EngineSound` records, CARSOUND), their banks, and the cars naming a set.
    pub sound_sets: usize,
    pub sound_banks: usize,
    pub cars_with_sound: usize,
    /// Items left out (their data or drawing did not build), one line each.
    pub left_out: Vec<String>,
    /// Everything else worth a line: cars with no database row, database rows with no car on the disc.
    pub notes: Vec<String>,
}

/// Step 4: the base records, every car and course of the disc whole, then the catalog of those built, handed to
/// `each` one at a time (built, handed on, dropped: one item in memory at a time); `decided` is what the installers
/// take from the `game` volume (the makers, GT2's insert facts). An item whose data or drawing
/// fails to build is left out and noted; an error from `each`, the base records, the car database or the cars'
/// shared files (executable, `crstim.arc`) stops the run.
///
/// Each item's origin names every file its build reads, in reading order: a car's model files, the car database
/// (when it has a row), the executable (wheel templates) and `crstim.arc` (reflection maps); a course's `.tro` and
/// `.trp`, the `.crsinfo`, its sky's `.bso` and `.bsp`, and `crstim.arc` (the glow flare).
pub fn whole(
    disc: &dyn DiscFiles,
    identity: &str,
    decided: &Decided,
    each: &mut dyn FnMut(Whole) -> Result<(), Error>,
) -> Result<WholeSummary, Error> {
    let mut sum = WholeSummary::default();
    let car_ids: Vec<String> = codes(disc)
        .iter()
        .map(|c| format!("gt2-{}", c.to_ascii_lowercase()))
        .collect();
    let (ins, gone) = inserts(decided, &car_ids)?;
    sum.notes.extend(gone);
    let mut first = base(disc, identity)?;
    match used_lots(disc) {
        Ok((l, gone)) => {
            (sum.used_lots, sum.used_cars) = (l.lots.len(), l.cars.len());
            sum.used_rows = l.lots.iter().map(Vec::len).sum();
            if let Some(first) = gone.first() {
                // (one line for all of them; the installer tells the player of notes of this form)
                let (n, all) = (gone.len(), gone.len() + sum.used_rows);
                sum.notes.push(format!("some used cars: left out: {n} of {all} in the lots, the first in {first}"));
            }
            let origin = Origin {
                made_by: vec![step()],
                inputs: usedcar::INPUTS.iter().map(|f| input(f)).collect(),
                parts: Vec::new(),
                found_on: vec![Found {
                    disc: identity.to_string(),
                    code: used_lots::GT2_ID.to_string(),
                }],
            };
            first.lots = Some((l, origin));
        }
        Err(e) => sum.left_out.push(format!("used lots: {}", e.0)),
    }
    match wheels::build(disc) {
        Ok(set) => {
            sum.wheels = set.textures.len();
            let origin = Origin {
                made_by: vec![step()],
                inputs: wheels::files(disc).iter().map(|f| input(f)).collect(),
                parts: Vec::new(),
                found_on: vec![Found {
                    disc: identity.to_string(),
                    code: GT2_WHEELS_ID.to_string(),
                }],
            };
            first.wheels = Some((set, origin));
        }
        Err(e) => sum.left_out.push(format!("wheels: {}", e.0)),
    }
    each(Whole::Base(Box::new(first)))?;
    match ui2d::build(disc) {
        Ok(u) => {
            sum.ui2d = true;
            each(Whole::Ui2d(Box::new(WholeUi2d {
                ui2d: u,
                origin: Origin {
                    made_by: vec![step()],
                    inputs: ui2d::inputs(disc)?,
                    parts: Vec::new(),
                    found_on: vec![Found {
                        disc: identity.to_string(),
                        code: ui2d::ID.to_string(),
                    }],
                },
            })))?;
        }
        Err(e) => sum.left_out.push(format!("ui2d: {}", e.0)),
    }
    match menuart::build(disc, decided) {
        Ok(u) => {
            sum.menu = true;
            let code = u.id.clone();
            each(Whole::Menu(Box::new(WholeUi2d {
                ui2d: u,
                origin: Origin {
                    made_by: vec![Step {
                        tool: Tool {
                            name: MENU_TOOL.into(),
                            version: Some(MENU_VERSION),
                        },
                        settings: Vec::new(),
                    }],
                    inputs: menuart::inputs(),
                    parts: Vec::new(),
                    found_on: vec![Found {
                        disc: identity.to_string(),
                        code,
                    }],
                },
            })))?;
        }
        Err(e) => sum.left_out.push(format!("menu art: {}", e.0)),
    }
    let db_bytes = inflated(disc, rows::CARDB)?.ok_or_else(|| Error(format!("{}: not in this image", rows::CARDB)))?;
    let origin = |inputs: Vec<Input>, code: &str| Origin {
        made_by: vec![step()],
        inputs,
        parts: Vec::new(),
        found_on: vec![Found {
            disc: identity.to_string(),
            code: code.to_string(),
        }],
    };
    let mut classic_parts = Vec::new();
    match classic::tables_record(disc) {
        Ok(c) => {
            sum.classic_tables = true;
            let inputs = classic::inputs(disc)?.iter().map(|f| input(f)).collect();
            classic_parts.push((c, origin(inputs, gt2_classic::TABLES_ID)));
        }
        Err(e) => sum.left_out.push(format!("classic tables: {}", e.0)),
    }
    let cars = classic::car_models(disc).and_then(|(m, mut files)| {
        let mut c = classic::cars_record(&db_bytes, m)?;
        let (arcade, colors, more) = classic::car_extras(disc)?;
        c.arcade_parts = Some(arcade);
        c.car_colors = Some(colors);
        files.extend(more);
        Ok((c, files))
    });
    match cars {
        Ok((c, files)) => {
            sum.classic_cars = c.cars.as_ref().map_or(0, |r| r.cars.len());
            sum.classic_models = c.models.as_ref().map_or(0, Vec::len);
            let mut inputs = vec![input(CARDB_INPUT)];
            inputs.extend(files.iter().map(|f| input(f)));
            classic_parts.push((c, origin(inputs, gt2_classic::CARS_ID)));
        }
        Err(e) => sum.left_out.push(format!("classic car rows: {}", e.0)),
    }
    match classic::events_record(disc) {
        Ok((c, files)) => {
            sum.classic_events = c.events.as_ref().map_or(0, Vec::len);
            match career::career_tables(disc).and_then(|(t, more)| Ok((career::installed(&c, &t)?, more))) {
                Ok((records, more)) => {
                    (sum.events, sum.licenses) = (records.events.len(), records.licenses.len());
                    let mut names: Vec<&String> = files.iter().collect();
                    names.extend(more.iter().filter(|m| !files.contains(m)));
                    each(Whole::Career(Box::new(WholeCareer {
                        records,
                        origin: origin(names.into_iter().map(|f| input(f)).collect(), CAREER_ID),
                        identity: identity.to_string(),
                    })))?;
                }
                Err(e) => sum.left_out.push(format!("events and licenses: {}", e.0)),
            }
            let inputs = files.iter().map(|f| input(f)).collect();
            classic_parts.push((c, origin(inputs, gt2_classic::EVENT_RULES_ID)));
        }
        Err(e) => sum.left_out.push(format!("classic event records: {}", e.0)),
    }
    match classic::demos_record(disc) {
        Ok(c) => {
            sum.classic_demos = c.demos.as_ref().map_or(0, Vec::len);
            let inputs = classic::demo_files().iter().map(|f| input(f)).collect();
            classic_parts.push((c, origin(inputs, gt2_classic::DEMOS_ID)));
        }
        Err(e) => sum.left_out.push(format!("classic license demos: {}", e.0)),
    }
    match classic::rally_record(disc) {
        Ok(c) => {
            sum.rally_ghosts = c.demos.as_ref().map_or(0, Vec::len);
            let files = c.demos.iter().flatten().map(|d| d.file.clone());
            let inputs = files.map(|f| input(&f)).collect();
            classic_parts.push((c, origin(inputs, gt2_classic::RALLY_ID)));
        }
        Err(e) => sum.left_out.push(format!("rally ghosts: {}", e.0)),
    }
    if !classic_parts.is_empty() {
        each(Whole::Classic(Box::new(WholeClassic { parts: classic_parts })))?;
    }
    let (sets, sound_notes) = sound::sets(disc, identity);
    sum.notes.extend(sound_notes);
    let sound_ids: BTreeMap<u32, String> = sets.iter().map(|(e, _)| (e.set, e.id.clone())).collect();
    if !sets.is_empty() {
        sum.sound_sets = sets.len();
        sum.sound_banks = sets.iter().map(|(e, _)| e.banks.len()).sum();
        let sets = sets
            .into_iter()
            .map(|(e, files)| {
                let o = origin(files.iter().map(|f| input(f)).collect(), &e.id);
                (e, o)
            })
            .collect();
        each(Whole::Sound(Box::new(WholeSound { sets })))?;
    }
    let db = rows::database(&db_bytes)?;
    let mut describe = Describe::open(disc, &db, decided)?;
    let shared = draw_car::Shared::read(disc)?;
    let (mut car_lines, mut course_lines) = (Vec::new(), Vec::new());
    let mut keys_on_disc = BTreeSet::new();
    for code in codes(disc) {
        keys_on_disc.extend(rows::car_key(&code));
        let built = match whole_car(disc, &db, &mut describe, identity, &code, &shared, &sound_ids, &ins) {
            Ok(b) => b,
            Err(e) => {
                sum.left_out.push(e.0);
                continue;
            }
        };
        sum.notes.extend(built.notes);
        let c = built.whole;
        sum.cars_with_sound += usize::from(c.car.engine_sound.is_some());
        sum.paints += c.car.visual.paints.len();
        sum.cars_with_chips += usize::from(c.car.paint_swatches.is_some());
        sum.paints_named += built.paints_named;
        sum.inserted += built.inserted;
        car_lines.push(car_line(&c.car, &c.origin));
        sum.cars += 1;
        sum.cars_filled += usize::from(built.filled);
        sum.race_bodies += usize::from(c.car.description.variant_of.is_some() && !c.car.rows.is_empty());
        sum.race_versions += usize::from(c.car.description.variant_of.is_some() && c.car.rows.is_empty());
        sum.cars_named += usize::from(!c.car.description.names.is_empty());
        each(Whole::Car(Box::new(c)))?;
    }
    sum.makers_from = std::mem::take(&mut describe.makers_from);
    let unused = db.cars.keys().filter(|k| !keys_on_disc.contains(*k)).count();
    if unused > 0 {
        sum.notes.push(format!(
            "car database: {unused} DbCar rows with no car model on the disc (no item holds them)"
        ));
    }
    for stem in course::stems(disc) {
        let item = match course(disc, identity, &stem) {
            Ok(i) => i,
            Err(e) => {
                sum.left_out.push(format!("course {stem}: data: {}", e.0));
                continue;
            }
        };
        let drawn = match course::head::build(disc, &stem) {
            Ok(d) => d,
            Err(e) => {
                sum.left_out.push(format!("course {stem}: drawing: {}", e.0));
                continue;
            }
        };
        let CourseData {
            physics,
            mut origin,
            facts,
            classic,
            ..
        } = item;
        match &classic {
            Some(_) => sum.classic_courses += 1,
            None => sum
                .notes
                .push(format!("course {stem}: no .crsinfo row: classic block left out")),
        }
        origin.inputs.extend(drawn.inputs);
        let minimap = match ui2d::minimap(disc, &stem, &physics.id) {
            Ok(m) => m,
            Err(e) => {
                sum.notes.push(format!("course {stem}: map left out: {}", e.0));
                None
            }
        };
        if minimap.is_some() {
            sum.minimaps += 1;
            origin.inputs.push(input(&ui2d::minimap_path(&stem)));
        }
        course_lines.push(course_line(&physics, &origin, &facts));
        sum.courses += 1;
        each(Whole::Course(Box::new(WholeCourse {
            stem,
            course: drawn.course,
            textures: drawn.textures,
            cells: drawn.cells,
            physics,
            minimap,
            classic,
            origin,
        })))?;
    }
    each(Whole::Catalog(catalog_of(car_lines, course_lines)))?;
    Ok(sum)
}
