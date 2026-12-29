//! Another GT2 disc's cars and courses beside the installed game's, as editions (`ovol-install ... edition <tag>`):
//! a disc built on GT2 (a mod, another region) adds its own to the `gt2` volume and
//! changes nothing the installed game reads.
//!
//! Which cars are added is one rule with no list of discs. Each car gets an identity: the SHA-256 of each of its
//! parts in a form without the car's code or any place in a table ([`identity`]). A car whose parts all equal an
//! installed car's is that car: the disc is added to its `Origin.found_on` and nothing else. Every other car is
//! written as `gt2-<code>~<tag>`, labeled, with the installed car of the same code as its stock car.
//!
//! | Part | What it holds |
//! |---|---|
//! | `spec` | the car's own database rows: the row in each of its part slots, every part row sold for it, tire sizes, compounds and surfaces by content. Left out: the dealer's price, the model year, the maker byte, string numbers, the sound set's number. A race body with no row: its racing modification row |
//! | `model.day`, `model.night` | the drawn car |
//! | `paint` | its textures |
//! | `sound` | its engine sound set's banks (the files' bytes) |
//!
//! What a car is called (its name, its paints' names) and what a dealer asks for it do not make it another car: two
//! revisions of GT2 itself name a hundred of the same cars differently.
//!
//! The added cars need rows, box facts and engine sounds of their own, so the edition brings a `gt2-classic-cars~<tag>`
//! record (its disc's car rows, and the box facts of the added cars) and the engine sound sets the installed game
//! lacks or has differently (`gt2-engine-NNNNN~<tag>`), and the source files all of it was made from, as disc parts.
//! The wheel templates and reflection maps every GT2 car is drawn with are the installed game's.
//!
//! **Courses** ([`courses`]): each is made whole from the disc's own files and compared by [`addon::course_parts`]; one that
//! equals an installed course is that course (a file only packed another way gives the same records), every other is
//! written as `gt2-<stem>~<tag>` with its own map and classic block.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::codec::{Codec, encode_blocks};
use ovol::format::{Error, sha256};
use ovol::insert::{Decided, Inserts};
use title_disc::disc::{DiscFiles, InMemory};
use title_disc::addon::{Adder, CourseIn, CourseRecords, Installed, Which, With, guard, piece};
pub use title_disc::edition::{
    Class, Edition, Item, Line, MARK, Outcome, banks_hash, differ, key, part, record, sound_hash, tag_of,
};
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::{CarLine, SAME_LOOK, SETTING_LABEL, SETTING_TAG};
use ovol::models::records::engine_sound::EngineSound;
use ovol::models::records::gt2_classic::{self, CarModelBox, Gt2Classic};
use ovol::models::records::gt2_rows::{CarRows, DbCar, DbEngine, DbRacingModify};
use ovol::models::records::origin::{Found, Origin, Part, Sha};
use ovol::models::records::texture::TexSet;

use crate::draw::car::{self as draw_car, codes};
use crate::install::{self, BuiltCar, CARDB_INPUT, Describe, Whole, enc, inflated, input, step};
use crate::vol::{Gt2Disc, VOL};
use crate::{classic, classic_rows, course, names, parts, program, rows, sound, ui2d};

fn bytes_of<T: Codec>(v: &T) -> Result<Vec<u8>, Error> {
    encode_blocks(v).map_err(|e| Error(e.0))
}

/// A car's own rows without its code or any place in a table: the row in each of its part slots, then every part
/// row sold for it, in table order. None: the car has no row.
fn own_rows(db: &CarRows, id: u32) -> Result<Option<Vec<u8>>, Error> {
    let Some(car) = db.cars.iter().find(|c| c.id == id) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    // the car row's own facts
    out.extend(bytes_of(&DbCar {
        upgrades_flag: car.upgrades_flag,
        ..DbCar::default()
    })?);
    let engine = |r: &DbEngine| DbEngine {
        owner: 0,
        str_layout: 0,
        str_valvetrain: 0,
        str_aspiration: 0,
        str_torque: 0,
        sound_set: 0,
        ..*r
    };
    let code = rows::car_code(id);
    let body = |r: &DbRacingModify| -> Result<Vec<u8>, Error> {
        // the body by how its code differs from the car's own
        let body = u32::try_from(r.body_id).map(rows::car_code).unwrap_or_default();
        let own = body.len() == 5 && body.get(..4) == code.get(..4);
        let name = if own { body.get(4..).unwrap_or_default() } else { &body };
        let mut b = bytes_of(&DbRacingModify {
            owner: 0,
            body_id: 0,
            ..*r
        })?;
        b.extend(name.as_bytes());
        b.push(0);
        Ok(b)
    };
    // a tire row's links by what they point at
    let linked = |size: u16, compound: u16| -> Result<Vec<u8>, Error> {
        let mut b = Vec::new();
        if let Some(s) = db.tire_size.get(usize::from(size)) {
            b.extend(bytes_of(s)?);
        }
        if let Some(c) = db.tire_compound.get(usize::from(compound)) {
            b.extend(bytes_of(c)?);
        }
        Ok(b)
    };
    macro_rules! table {
        ($($table:ident $slot:ident $form:expr;)*) => {$(
            out.extend(stringify!($table).as_bytes());
            if let Some(r) = db.$table.get(usize::from(car.$slot)) {
                out.push(1);
                out.extend($form(r)?);
            }
            for r in db.$table.iter().filter(|r| r.owner == id) {
                out.push(2);
                out.extend($form(r)?);
            }
        )*};
    }
    macro_rules! plain {
        ($ty:ident) => {
            |r: &ovol::models::records::gt2_rows::$ty| {
                bytes_of(&ovol::models::records::gt2_rows::$ty { owner: 0, ..*r })
            }
        };
    }
    table! {
        brake part_brake plain!(DbBrake);
        brake_controller part_brake_controller plain!(DbBrakeController);
        steer part_steer plain!(DbSteer);
        chassis part_chassis plain!(DbChassis);
        lightweight part_lightweight plain!(DbLightweight);
        racing_modify part_racing_modify body;
        engine part_engine |r| bytes_of(&engine(r));
        port_polish part_port_polish plain!(DbPortPolish);
        engine_balance part_engine_balance plain!(DbEngineBalance);
        displacement part_displacement plain!(DbDisplacement);
        computer part_computer plain!(DbComputer);
        na_tune part_na_tune plain!(DbNaTune);
        turbo_kit part_turbo_kit plain!(DbTurboKit);
        drivetrain part_drivetrain plain!(DbDrivetrain);
        flywheel part_flywheel plain!(DbFlywheel);
        clutch part_clutch plain!(DbClutch);
        propeller_shaft part_propeller_shaft plain!(DbPropellerShaft);
        gear part_gear plain!(DbGear);
        suspension part_suspension plain!(DbSuspension);
        intercooler part_intercooler plain!(DbIntercooler);
        muffler part_muffler plain!(DbMuffler);
        lsd part_lsd plain!(DbLsd);
        asc part_asc plain!(DbAsc);
        tcs part_tcs plain!(DbTcs);
        tires_front part_tires_front |r: &ovol::models::records::gt2_rows::DbTiresFront| {
            let mut b = linked(r.size, r.compound)?;
            if let Some(f) = db.tire_force_vol.get(usize::from(r.force_vol)) {
                b.extend(bytes_of(f)?);
            }
            b.extend(bytes_of(&ovol::models::records::gt2_rows::DbTiresFront {
                owner: 0, size: 0, compound: 0, force_vol: 0, ..*r
            })?);
            Ok::<_, Error>(b)
        };
        tires_rear part_tires_rear |r: &ovol::models::records::gt2_rows::DbTiresRear| {
            let mut b = linked(r.size, r.compound)?;
            b.extend(bytes_of(&ovol::models::records::gt2_rows::DbTiresRear {
                owner: 0, size: 0, compound: 0, ..*r
            })?);
            Ok::<_, Error>(b)
        };
    }
    if let Some(w) = db.wheel.get(usize::from(car.part_wheel)) {
        out.extend(bytes_of(w)?);
    }
    Ok(Some(out))
}

/// Car `code`'s `spec` part: its own rows, or for a race body with none the racing modification that names it.
fn spec_part(db: &CarRows, code: &str) -> Result<Part, Error> {
    let Some(key) = rows::car_key(code) else {
        return Ok(part("spec", b""));
    };
    if let Some(b) = own_rows(db, key)? {
        return Ok(part("spec", &b));
    }
    let row = db
        .racing_modify
        .iter()
        .find(|r| u32::try_from(r.body_id).ok() == Some(key) && r.owner != key);
    match row {
        Some(r) => Ok(part(
            "spec",
            &bytes_of(&DbRacingModify {
                owner: 0,
                body_id: 0,
                ..*r
            })?,
        )),
        None => Ok(part("spec", b"")),
    }
}

/// A car's identity parts (module docs), sorted by role: `db` the car rows of its disc, `sound` the hash of its
/// engine sound set (None: no set).
pub fn identity(db: &CarRows, code: &str, car: &Car, textures: &TexSet, sound: Option<Sha>) -> Result<Vec<Part>, Error> {
    let mut day = car.visual.clone();
    let night = day.night.take();
    for p in &mut day.paints {
        p.name.clear();
        p.code.clear();
    }
    Ok(vec![
        part("model.day", &bytes_of(&day)?),
        part("model.night", &bytes_of(&night)?),
        part("paint", &bytes_of(textures)?),
        part("sound", &sound.map(|s| s.to_vec()).unwrap_or_default()),
        spec_part(db, code)?,
    ])
}

/// What the installed GT2 volume says an edition is compared with.
pub struct Stock<'a> {
    pub base: Installed<'a>,
    rows: CarRows,
}

impl<'a> Stock<'a> {
    /// Reads it ([`Installed::open`]).
    pub fn open(vol: &'a Volume) -> Result<Stock<'a>, Error> {
        let base = Installed::open(vol, "GT2", &step().tool, Some(install::INSTALL_ID))?;
        let classic: Gt2Classic = record(vol, gt2_classic::CARS_ID, Kind::Gt2Classic)?;
        let rows = classic
            .cars
            .ok_or_else(|| Error(format!("{}: no car rows", gt2_classic::CARS_ID)))?;
        Ok(Stock { base, rows })
    }

    /// The two files every car is drawn with, from the installed game's stored source files: the executable (wheel
    /// templates) and `crstim.arc` (reflection maps). They are the game's, not a car's; another revision of the
    /// executable also has them elsewhere.
    fn shared(&self) -> Result<InMemory, Error> {
        let mut m = InMemory::default();
        let cd = |n: &str| (parts::CD, format!("cd/{n}"), n.to_string());
        let arc = (parts::VOL_ROOT, "crstim.arc".to_string(), "crstim.arc".to_string());
        let read = |m: &mut InMemory, (part, stored, name): (&str, String, String)| -> Result<(), Error> {
            let id = parts::part_id(&self.base.disc, part);
            let o: Origin = record(self.base.vol, &id, Kind::Origin)?;
            let Some(k) = o.inputs.iter().position(|i| i.name == stored) else {
                return Ok(());
            };
            let key = Key {
                id: id.clone(),
                kind: Kind::Source.tag(),
                sub: k as u32,
            };
            let d = self
                .base
                .vol
                .unpacked(&key)
                .ok_or_else(|| Error(format!("{id}: {stored} not installed")))?
                .map_err(|e| Error(format!("{id}: {stored}: {e}")))?;
            m.0.insert(name, d);
            Ok(())
        };
        for f in [cd(program::USUAL), cd("SYSTEM.CNF"), arc] {
            read(&mut m, f)?;
        }
        if let Some(boot) = title_disc::disc::boot_file(&m).filter(|b| b != program::USUAL) {
            read(&mut m, cd(&boot))?;
        }
        Ok(m)
    }
}

/// A disc's files, only some of them.
struct Only<'a> {
    disc: &'a dyn DiscFiles,
    keep: BTreeSet<String>,
}

impl DiscFiles for Only<'_> {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.keep.contains(path).then(|| self.disc.file(path)).flatten()
    }
    fn paths(&self) -> Vec<String> {
        self.keep.iter().cloned().collect()
    }
}

/// What names an added car's maker besides its own name.
#[derive(Default)]
struct Makers {
    /// Every maker's display name, lowercase, and its ID (the makers).
    names: Vec<(String, String)>,
    /// The maker of the installed cars sharing a code's first four characters; None: more than one.
    families: BTreeMap<String, Option<String>>,
    /// The installed cars whose name starts with a word (`corvette`): how many, and their one maker.
    words: BTreeMap<String, (usize, Option<String>)>,
    /// The disc's own maker column is in use.
    row_byte: bool,
    /// The makers' bytes and how GT2's names spell them.
    spelled: names::MakerNames,
}

/// This many installed cars must start with a word before it stands for their maker.
const MODEL_CARS: usize = 3;

fn shown(car: &Car) -> &str {
    let n = &car.description.names;
    let us = n.iter().find(|(l, _)| l == "en-US").or_else(|| n.first());
    us.map(|(_, n)| n.as_str()).unwrap_or_default()
}

fn first_word(car: &Car) -> Option<String> {
    shown(car).split(' ').next().filter(|w| w.len() > 2).map(str::to_lowercase)
}

impl Makers {
    /// With the makers' names (the `game` volume's).
    fn new(decided: &Decided) -> Makers {
        let m = &decided.makers;
        let names = m.makers.iter().flat_map(|m| m.names.iter().map(|(_, n)| (n.to_lowercase(), m.id.clone())));
        Makers {
            names: names.collect(),
            spelled: names::MakerNames::of(decided),
            ..Makers::default()
        }
    }

    /// An installed car of code `code`.
    fn add(&mut self, code: &str, car: &Car) {
        let own = &car.description.maker;
        let keep = |m: &mut Option<String>| {
            if m != own {
                *m = None;
            }
        };
        let family = self.families.entry(code.chars().take(4).collect());
        family.and_modify(keep).or_insert_with(|| own.clone());
        if let Some(w) = first_word(car) {
            let e = self.words.entry(w).or_insert_with(|| (0, own.clone()));
            e.0 += 1;
            keep(&mut e.1);
        }
    }

    /// An added car's maker and where it came from: the one its shown name starts with; else the installed car's of
    /// the same code (`twin`, with the parts that differ) when that has the same name or the same model; else the one
    /// maker of the installed cars whose names start with the same word (at least [`MODEL_CARS`]) or who share its
    /// first four code characters; else the disc's own when its maker column is in use. None is better than a wrong
    /// one.
    fn of(&self, car: &Car, code: &str, twin: Option<(&Car, &[String])>) -> (Option<String>, &'static str) {
        if let Some(m) = self.spelled.in_name(shown(car)) {
            return (Some(m.to_string()), "name");
        }
        let name = shown(car).to_lowercase();
        let starts = |m: &&(String, String)| {
            name.strip_prefix(m.0.as_str())
                .is_some_and(|r| r.is_empty() || r.starts_with(' '))
        };
        if let Some((_, m)) = self.names.iter().filter(starts).max_by_key(|(n, _)| n.len()) {
            return (Some(m.clone()), "name");
        }
        if let Some((t, diff)) = twin {
            let model = !diff.iter().any(|d| d == "model.day");
            if (model || shown(t) == shown(car)) && t.description.maker.is_some() {
                return (t.description.maker.clone(), "stock car");
            }
        }
        let word = first_word(car).and_then(|w| self.words.get(&w));
        if let Some((n, Some(m))) = word
            && *n >= MODEL_CARS
        {
            return (Some(m.clone()), "model name");
        }
        if let Some(Some(m)) = self.families.get(code.get(..4).unwrap_or_default()) {
            return (Some(m.clone()), "stock family");
        }
        if self.row_byte && car.description.maker.is_some() {
            return (car.description.maker.clone(), "row");
        }
        (None, "none")
    }
}

/// The part and stored name of the file an origin names `name` (`carobj/evo5n.cdo` is stored as
/// `carobj/evo5n.cdo.gz`; a disc file outside the volume is in part `cd`).
fn stored(gt2: &Gt2Disc, name: &str) -> Result<(String, String), Error> {
    for p in [format!("{name}.gz"), name.to_string()] {
        if gt2.members.contains_key(&p) {
            let dir = p.split_once('/').map_or(parts::VOL_ROOT, |(d, _)| d).to_string();
            return Ok((dir, p));
        }
    }
    if name != VOL && gt2.size(name).is_some() {
        return Ok((parts::CD.to_string(), format!("cd/{name}")));
    }
    Err(Error(format!("{name}: not in this image")))
}

/// Builds the edition of disc `gt2` (`disc`: its identity) against the install `stock`, handing each content file
/// to `each` (the cars, the edition's classic record and sound sets, the courses, then the disc parts). The catalog and
/// the installed cars' `found_on` are the caller's to write ([`Outcome`]).
pub fn run(
    gt2: &Gt2Disc,
    disc: &str,
    (ed, decided): (&Edition, &Decided),
    stock: &Stock,
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<Outcome, Error> {
    let tune = |_: &Car| None;
    let with = With { ed, which: Which::Every, step: step(), tune: &tune, line: None, always: false, decided };
    let mut add = Adder::new(with, &stock.base)?;
    let stems = course::stems(gt2);
    let codes = codes(gt2);
    let all = codes.len() + stems.len();
    // a car database that does not read costs the cars, not the courses
    let (mut lines, mut inputs) = match piece("the cars", || CarFiles::read(gt2, disc, stock, decided)) {
        Ok(f) => cars(gt2, disc, (ed, decided), stock, (f, codes, all), &mut add.out, each)?,
        Err(e) => {
            add.out.left_out.push(e.0);
            Default::default()
        }
    };
    courses(gt2, disc, &stems, &mut add, (all - stems.len(), all), each)?;
    inputs.extend(std::mem::take(&mut add.inputs));
    let mut by_part: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in &inputs {
        let (p, name) = stored(gt2, f)?;
        by_part.entry(p).or_default().insert(name);
    }
    for (p, names) in by_part {
        each(Item::Part(parts::part_id(disc, &p), p, names.into_iter().collect()))?;
    }
    let mut out = add.finish();
    out.catalog.cars.append(&mut lines);
    out.catalog.cars.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// The disc's courses, each made whole and handed to `add`; `at` so many of so many things are looked at by now.
fn courses(
    gt2: &Gt2Disc,
    disc: &str,
    stems: &[String],
    add: &mut Adder,
    (at, all): (usize, usize),
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<(), Error> {
    // (a list it does not have: nothing is known about what it offers)
    let arcade = guard(|| crate::classic::arcade_courses(gt2)).ok().filter(|l| !l.is_empty());
    for (k, stem) in stems.iter().enumerate() {
        each(Item::At(at + k, all))?;
        let built = piece(&format!("course {stem}"), || {
            let d = install::course(gt2, disc, stem)?;
            let drawn = course::head::build(gt2, stem)?;
            let map = guard(|| ui2d::minimap(gt2, stem, &d.physics.id));
            Ok((d, drawn, map))
        });
        let (d, drawn, map) = match built {
            Ok(b) => b,
            Err(e) => {
                add.out.left_out.push(e.0);
                continue;
            }
        };
        if d.classic.is_none() {
            add.out.left_out.push(format!("course {stem}: no .crsinfo row"));
            continue;
        }
        let mut origin = d.origin;
        origin.inputs.extend(drawn.inputs);
        let map = map.unwrap_or_else(|e| {
            add.out.notes.push(format!("course {stem}: map left out: {}", e.0));
            None
        });
        if map.is_some() {
            origin.inputs.push(input(&ui2d::minimap_path(stem)));
        }
        let line = install::course_line(&d.physics, &origin, &d.facts);
        let records = CourseRecords {
            course: drawn.course,
            physics: d.physics,
            textures: drawn.textures,
            cells: drawn.cells,
            map,
            classic: d.classic,
        };
        let offered = arcade.as_ref().map(|l| l.iter().any(|c| c.id == line.id));
        add.course(CourseIn { code: stem.clone(), records, origin, line, offered }, each)?;
    }
    Ok(())
}

/// What the disc's cars are made from, read before the first one.
struct CarFiles {
    db_bytes: Vec<u8>,
    db: rows::Database,
    /// Its rows as the edition's classic record holds them.
    classic: CarRows,
    describe: Describe,
    shared: draw_car::Shared,
    sets: Vec<(EngineSound, Vec<String>)>,
    sound_notes: Vec<String>,
}

impl CarFiles {
    fn read(gt2: &Gt2Disc, disc: &str, stock: &Stock, decided: &Decided) -> Result<CarFiles, Error> {
        let files: &dyn DiscFiles = gt2;
        let db_bytes =
            inflated(files, rows::CARDB)?.ok_or_else(|| Error(format!("{}: not in this image", rows::CARDB)))?;
        let db = rows::database(&db_bytes)?;
        let (sets, sound_notes) = sound::sets(files, disc);
        Ok(CarFiles {
            classic: classic_rows::car_rows(&rows::gtdt(&db_bytes)?)?,
            describe: Describe::open(files, &db, decided)?,
            shared: draw_car::Shared::read(&stock.shared()?)?,
            db_bytes,
            db,
            sets,
            sound_notes,
        })
    }
}

/// The disc's cars: what of them is added goes to `each`, what is found to `out`; their catalog lines and source files.
fn cars(
    gt2: &Gt2Disc,
    disc: &str,
    (ed, decided): (&Edition, &Decided),
    stock: &Stock,
    (from, codes, steps): (CarFiles, Vec<String>, usize),
    out: &mut Outcome,
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<(Vec<CarLine>, BTreeSet<String>), Error> {
    let files: &dyn DiscFiles = gt2;
    let CarFiles { db_bytes, db, classic: classic_rows, mut describe, shared, sets, sound_notes } = from;
    let stock_rows = &stock.rows;
    let stock = &stock.base;
    // the game's own cars by identity, their own code first
    let mut by_hash: BTreeMap<Sha, Vec<String>> = BTreeMap::new();
    let mut theirs: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    let mut sounds: BTreeMap<String, Sha> = BTreeMap::new();
    let mut makers = Makers::new(decided);
    let gt2_file = decided.record("gt2").map(|r| r.file.clone()).unwrap_or_default();
    let decided = decided.editions();
    let hash = |parts: &[Part]| {
        Origin {
            parts: parts.to_vec(),
            ..Origin::default()
        }
        .content_hash()
        .unwrap_or_default()
    };
    // (not another edition's: it can be taken out, and this one keeps what it brought)
    for line in stock.catalog.cars.iter().filter(|c| tag_of(&c.id).is_none()) {
        let car: Car = record(stock.vol, &line.id, Kind::Car)?;
        let tex: TexSet = record(stock.vol, &line.id, Kind::TexSet)?;
        let set = match &car.engine_sound {
            Some(s) => Some(match sounds.get(&s.part) {
                Some(h) => *h,
                None => {
                    let h = sound_hash(stock.vol, &s.part)?;
                    sounds.insert(s.part.clone(), h);
                    h
                }
            }),
            None => None,
        };
        let code = line.id.strip_prefix("gt2-").unwrap_or(&line.id);
        makers.add(code, &car);
        let parts = identity(stock_rows, code, &car, &tex, set)?;
        by_hash.entry(hash(&parts)).or_default().push(line.id.clone());
        theirs.insert(line.id.clone(), parts);
    }

    // the disc's cars (GT2's own facts are not applied to an edition's)
    let none = Inserts {
        file: gt2_file,
        entries: Vec::new(),
    };
    // its maker column is in use when no one maker has more than half of the rows
    let mut bytes: BTreeMap<u8, usize> = BTreeMap::new();
    for c in &db.typed.cars {
        *bytes.entry(c.maker).or_default() += 1;
    }
    makers.row_byte = bytes.values().all(|n| n * 2 <= db.typed.cars.len());
    if !makers.row_byte {
        out.notes
            .push("the car database gives most cars one maker: makers from the names and the installed cars instead".into());
    }
    // its sound sets: the installed record where the banks are the same files, else the edition's own
    out.notes.extend(sound_notes);
    let mut sound_ids = BTreeMap::new();
    let mut set_hash = BTreeMap::new();
    let mut set_files = BTreeMap::new();
    for (e, inputs) in &sets {
        let mut banks = Vec::new();
        for (b, f) in e.banks.iter().zip(bank_files(e, inputs)) {
            let d = files.file(&f).ok_or_else(|| Error(format!("{f}: unreadable")))?;
            banks.push((b.role, sha256(&d)));
        }
        let h = banks_hash(banks);
        let same = match sounds.get(&e.id) {
            Some(s) => *s == h,
            None => match stock.vol.find(&key(&e.id, Kind::EngineSound)) {
                Some(_) => sound_hash(stock.vol, &e.id)? == h,
                None => false,
            },
        };
        sound_ids.insert(e.set, if same { e.id.clone() } else { ed.id(&e.id) });
        set_hash.insert(e.set, h);
        set_files.insert(e.set, bank_files(e, inputs));
    }

    let mut settings = step();
    settings.settings = vec![
        (SETTING_TAG.to_string(), ed.tag.clone()),
        (SETTING_LABEL.to_string(), ed.label.clone()),
    ];
    let stock_ids: BTreeSet<&str> = stock.catalog.cars.iter().map(|c| c.id.as_str()).collect();
    let mut lines: Vec<CarLine> = Vec::new();
    let mut added: BTreeSet<String> = BTreeSet::new();
    let mut inputs: BTreeSet<String> = BTreeSet::new();
    let mut models: Vec<CarModelBox> = Vec::new();
    let mut model_files: Vec<String> = Vec::new();
    let mut used_sets: BTreeSet<u32> = BTreeSet::new();
    // a race body is written after the road cars, when it is known which car it belongs to
    let mut bodies: Vec<BuiltCar> = Vec::new();
    for (k, code) in codes.into_iter().enumerate() {
        each(Item::At(k, steps))?;
        let lower = code.to_ascii_lowercase();
        let built = guard(|| {
            let b = install::whole_car(files, &db, &mut describe, disc, &code, &shared, &sound_ids, &none)?;
            let sound = b.sound_set.and_then(|n| set_hash.get(&n).copied());
            let parts = identity(&db.typed, &lower, &b.whole.car, &b.whole.textures, sound)?;
            let model = match classic::packed_car_code(&lower) {
                Some(k) => {
                    let f = format!("carobj/{code}.cdo");
                    let d = inflated(files, &format!("{f}.gz"))?.ok_or_else(|| Error(format!("{f}: not in this image")))?;
                    let m = classic::car_model_box(k, &d).map_err(|e| Error(format!("{f}: {}", e.0)))?;
                    Some((m, f))
                }
                None => None,
            };
            Ok((b, parts, model))
        });
        let (built, parts, model) = match built {
            Ok(b) => b,
            Err(e) => {
                let named = e.0.starts_with("car ");
                out.left_out.push(if named { e.0 } else { format!("car {code}: {}", e.0) });
                continue;
            }
        };
        let BuiltCar {
            mut whole,
            filled,
            sound_set,
            notes,
            ..
        } = built;
        let stock_id = whole.car.id.clone();
        let name = whole.car.description.names.first().map(|(_, n)| n.clone()).unwrap_or_default();
        let same = by_hash.get(&hash(&parts)).and_then(|v| {
            v.iter().find(|i| **i == stock_id).or_else(|| v.first()).cloned()
        });
        if let Some(id) = same {
            out.also.entry(id.clone()).or_default().push(code.clone());
            out.lines.push(Line {
                code,
                class: Class::Same(id),
                filled,
                name,
                maker: None,
                maker_from: "",
                added: false,
            });
            continue;
        }
        let twin = match stock_ids.contains(stock_id.as_str()) {
            true => Some((
                record::<Car>(stock.vol, &stock_id, Kind::Car)?,
                theirs.get(&stock_id).map(|t| differ(t, &parts)).unwrap_or_default(),
            )),
            false => None,
        };
        let (who, maker_from) = match decided.maker_of(&ed.id(&stock_id)) {
            Some(m) => (Some(m.to_string()), "decided"),
            None => makers.of(&whole.car, &lower, twin.as_ref().map(|(c, d)| (c, d.as_slice()))),
        };
        out.notes.extend(notes);
        whole.car.id = ed.id(&stock_id);
        whole.car.description.maker = who.clone();
        whole.car.description.label = Some(ed.label.clone());
        // (the wheel templates and reflection maps are the installed game's: [`Stock::shared`])
        whole.origin.inputs.retain(|i| !shared.inputs.iter().any(|s| s.name == i.name));
        whole.origin.parts = parts;
        for s in &mut whole.origin.made_by {
            if s.tool == settings.tool {
                *s = settings.clone();
                if twin.as_ref().is_some_and(|(_, d)| *d == ["spec"]) {
                    s.settings.push((SAME_LOOK.to_string(), stock_id.clone()));
                }
            }
        }
        whole.origin.made_by.extend(decided.step(&whole.car.id));
        if let Some((m, f)) = model {
            models.push(m);
            model_files.push(f);
        }
        if let Some(n) = sound_set.filter(|n| sound_ids.get(n).is_some_and(|i| ed.holds(i))) {
            used_sets.insert(n);
        }
        inputs.extend(whole.origin.inputs.iter().map(|i| i.name.clone()));
        added.insert(stock_id.clone());
        out.lines.push(Line {
            code,
            class: twin.map_or(Class::New, |(_, d)| Class::Changed(d)),
            filled,
            name,
            maker: who,
            maker_from,
            added: true,
        });
        let built = BuiltCar {
            whole,
            filled,
            paints_named: 0,
            inserted: 0,
            sound_set,
            notes: Vec::new(),
        };
        if built.whole.car.description.variant_of.is_some() {
            bodies.push(built);
        } else {
            lines.push(write_car(built, &stock_ids, each)?);
        }
    }
    for mut b in bodies {
        let d = &mut b.whole.car.description;
        d.variant_of = d.variant_of.take().and_then(|road| {
            if added.contains(&road) {
                Some(ed.id(&road))
            } else {
                stock_ids.contains(road.as_str()).then_some(road)
            }
        });
        lines.push(write_car(b, &stock_ids, each)?);
    }

    let origin = |inputs: Vec<String>, code: &str| Origin {
        made_by: vec![settings.clone()],
        inputs: inputs.iter().map(|f| input(f)).collect(),
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.to_string(),
            code: code.to_string(),
        }],
    };
    if !added.is_empty() {
        models.sort_by_key(|m| m.car);
        let id = ed.id(gt2_classic::CARS_ID);
        let rec = Gt2Classic {
            id: id.clone(),
            cars: Some(classic_rows),
            ..classic::cars_record(&db_bytes, models)?
        };
        let mut from = vec![CARDB_INPUT.to_string()];
        from.extend(model_files);
        inputs.extend(from.iter().cloned());
        let o = origin(from, gt2_classic::CARS_ID);
        each(Item::Records(
            ed.classic_file(),
            vec![enc(Kind::Gt2Classic, 0, &rec, &id)?, enc(Kind::Origin, 0, &o, &id)?],
        ))?;
    }
    if !used_sets.is_empty() {
        // numbered among the files the edition stores
        let keep: BTreeSet<String> = used_sets.iter().filter_map(|n| set_files.get(n)).flatten().cloned().collect();
        inputs.extend(keep.iter().cloned());
        let (own, _) = sound::sets(&Only { disc: files, keep }, disc);
        // the effects (blow-off, squeal) are the installed game's
        let effects = stock
            .catalog
            .cars
            .iter()
            .filter(|c| tag_of(&c.id).is_none())
            .find_map(|c| record::<Car>(stock.vol, &c.id, Kind::Car).ok()?.engine_sound)
            .map(|s| record::<EngineSound>(stock.vol, &s.part, Kind::EngineSound))
            .transpose()?
            .map(|e| e.effects)
            .unwrap_or_default();
        let mut recs = Vec::new();
        for (mut e, from) in own {
            let id = ed.id(&e.id);
            let o = origin(from, &e.id);
            e.id = id.clone();
            e.effects = effects.clone();
            recs.push(enc(Kind::EngineSound, 0, &e, &id)?);
            recs.push(enc(Kind::Origin, 0, &o, &id)?);
            out.sets += 1;
        }
        each(Item::Records(ed.sound_file(), recs))?;
    }
    Ok((lines, inputs))
}

/// A set's bank files in its banks' order.
fn bank_files(e: &EngineSound, inputs: &[String]) -> Vec<String> {
    e.banks
        .iter()
        .filter_map(|b| {
            inputs
                .iter()
                .find(|f| sound::bank_name(f) == Some((e.set, b.role)))
                .cloned()
        })
        .collect()
}

/// Hands a car on and gives its catalog line; `edition_of` only where the stock car is installed.
fn write_car(
    b: BuiltCar,
    stock: &BTreeSet<&str>,
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<CarLine, Error> {
    let mut line = install::car_line(&b.whole.car, &b.whole.origin);
    line.source.edition_of = line.source.edition_of.filter(|s| stock.contains(s.as_str()));
    let w = Whole::Car(Box::new(b.whole));
    each(Item::Records(w.path(), w.records()?))?;
    Ok(line)
}

#[cfg(test)]
mod tests;
