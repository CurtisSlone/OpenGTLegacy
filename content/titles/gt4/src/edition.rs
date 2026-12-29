//! Another GT4 disc's cars and courses beside the installed game's, as an edition: a disc
//! built on GT4 (the Spec II mod, another region) adds its own to the `gt4` volume and changes nothing the installed game
//! reads. This is the disc's half: it makes each car and course whole and hands it to [`addon::Adder`], which compares it
//! with what is installed ([`addon::car_parts`], [`addon::course_parts`]) and adds what differs as `gt4-<code>~<tag>`.
//! There is no list of discs.
//!
//! **Which cars are added**: a car the installed game does not offer (no car of its code, or only
//! a model with no row in the database) and a car that looks different (model or paint). One that differs from an offered
//! car in its specs or its sound alone is not: a mod sets the default tires and the engine sounds of nearly every car
//! (Spec II: 678 of 743). [`Which::Every`] adds those too.
//!
//! Row and string numbers are not compared: a mod that adds rows moves them all. Only the cars of the disc's own list are
//! added: a car file with no SpecDB row is a model the disc does not offer (the opposite is common: a mod gives a row to a
//! model the installed game only has the file of).
//!
//! **Courses:** every one that differs in anything seen or driven. A course whose files are byte for byte the installed
//! ones is not built to know that.
//!
//! A GT4 car is raced from its record alone, so an edition here has no record of rows as GT2's has.

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::insert::{Decided, Field, inserted};
use title_disc::disc::DiscFiles;
use title_disc::addon::{self, Adder, Banks, CarIn, CourseIn, CourseRecords, Installed, Which, With, piece};
use title_disc::edition::{Edition, Item, Outcome, record, tag_of};
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::Physics;
use ovol::models::records::origin::{Input, Step, Tool};
use ovol::models::records::race_lines::Liner;

use crate::draw::car as draw_car;
use crate::install::{self, Tuner, whole_origin};
use crate::vol::Gt4Disc;
use crate::{course, data, names, parts};

/// The database's list of cars: a car with a row there is one the disc offers (an input of its `Origin`).
const CAR_LIST: &str = "/GENERIC_CAR.dbt";

/// The tool that made the installed items, at the version an edition can be compared with.
pub fn tool() -> Tool {
    Tool {
        name: data::TOOL.into(),
        version: Some(data::VERSION),
    }
}

/// Builds the edition of disc `gt4` (`disc`: its identity, `listing`: [`parts::listing`]) against the install `stock`,
/// handing each content file to `each` (the cars, the courses, the edition's sound sets, then the disc parts). The catalog
/// and the installed cars' `found_on` are the caller's to write ([`Outcome`]).
pub fn run(
    gt4: &Gt4Disc,
    disc: &str,
    listing: &BTreeMap<String, Vec<(String, parts::Src)>>,
    (ed, which): (&Edition, Which),
    stock: &Installed,
    (tune, line, decided): (Tuner<'_>, Liner<'_>, &Decided),
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<Outcome, Error> {
    // the part each of the disc's files is in
    let part_of: BTreeMap<String, String> =
        listing.iter().flat_map(|(p, files)| files.iter().map(|(n, _)| (n.clone(), p.clone()))).collect();
    let mut banks = Banks::new("gt4", part_of.keys());
    let step = Step { tool: tool(), settings: Vec::new() };
    let mut add = Adder::new(With { ed, which, step, tune, line: Some(line), always: false, decided }, stock)?;
    let makers = data::MakerIds::of(decided);
    let sdb = match piece("the car database", || data::Specdb::open(gt4)) {
        Ok(s) => Some(s),
        Err(e) => {
            add.out.left_out.push(e.0);
            None
        }
    };
    let codes = if sdb.is_some() { data::car_codes(gt4) } else { Vec::new() };
    let tracks = course::names(gt4);
    let (mut at, of) = (0, codes.len() + tracks.len());
    if let Some(sdb) = &sdb {
        add.read_cars(&|_| {}, &|l, from| {
            // (a model with no row may be shown with another car's figures: its origin says whose)
            tag_of(&l.id).is_none()
                && inserted(from, Field::DataFrom).is_empty()
                && from.inputs.iter().any(|i| i.name.ends_with(CAR_LIST))
        })?;
        for code in &codes {
            each(Item::At(at, of))?;
            at += 1;
            if sdb.row_of(code).is_none() {
                add.out.left_out.push(format!("{code}: a model with no row in the disc's car list"));
                continue;
            }
            let built = piece(&format!("car {code}"), || {
                Ok((data::car(sdb, disc, code, &makers)?, draw_car::from_disc(gt4, sdb, code)?))
            });
            let (mut b, drawing) = match built {
                Ok(b) => b,
                Err(e) => {
                    add.out.left_out.push(e.0);
                    continue;
                }
            };
            let set = data::sound_set(&b.title);
            let sound = match set {
                Some(n) => banks.set(n, &mut add, &|f| gt4.file(f))?,
                None => None,
            };
            if let (Some(n), None) = (set, &sound) {
                add.out.notes.push(format!("{code}: engine sound set {n} is not on the disc: no engine sound"));
            }
            b.car.visual = drawing.visual;
            b.car.draw = Some(drawing.draw);
            b.car.paint_lighting = drawing.paint_lighting;
            let own = sound.as_ref().is_some_and(|s| ed.holds(&s.0));
            let c = CarIn {
                code: code.clone(),
                car: b.car,
                textures: drawing.textures,
                origin: whole_origin(b.origin, gt4, &sdb.dir, code, true),
                sound,
            };
            if add.car(c, &|_: &mut Car| {}, each)?
                && own
                && let Some(n) = set
            {
                banks.used.insert(n);
            }
        }
    }

    let had = addon::sources(stock.vol, &parts::part_id(&stock.disc, ""));
    let shown = names::CourseNames::read(gt4);
    for name in &tracks {
        each(Item::At(at, of))?;
        at += 1;
        let id = course::course_id(name);
        let snow = sdb.as_ref().is_some_and(|s| s.is_snow(name));
        let built = piece(&format!("course {name}"), || {
            let files: Vec<(String, Vec<u8>)> = course::inputs(gt4, name)
                .into_iter()
                .filter_map(|n| gt4.file(&n).map(|b| (n, b)))
                .collect();
            let installed = stock.catalog.courses.iter().any(|c| c.id == id);
            if installed && addon::same_sources(&had, &files) && was_snow(stock, &id)? == snow {
                return Ok(None);
            }
            course::from_disc(gt4, name).map(Some)
        });
        let mut b = match built {
            Ok(Some(b)) => b,
            Ok(None) => {
                add.same_course(name, &id);
                continue;
            }
            Err(e) => {
                add.out.left_out.push(e.0);
                continue;
            }
        };
        b.physics.snow = snow;
        b.course.names = shown.names(name);
        let mut origin = install::course_origin(gt4, disc, name);
        origin.inputs.extend(shown.sources(name).into_iter().map(|name| Input { name, sha: None }));
        let line = install::course_line(&b.physics, &b.course.names, name, &tracks, disc);
        let records = CourseRecords {
            course: b.course,
            physics: b.physics,
            textures: b.textures,
            cells: b.cells,
            map: None,
            classic: None,
        };
        add.course(CourseIn { code: name.clone(), records, origin, line, offered: None }, each)?;
    }

    add.files(&banks, (disc, &part_of), parts::part_id, &|n| gt4.contents(n).ok(), each)?;
    Ok(add.finish())
}

/// Whether installed course `id` is a snow course (it is the database's word, not the course file's).
fn was_snow(stock: &Installed, id: &str) -> Result<bool, Error> {
    let p: Physics = record(stock.vol, id, Kind::Physics)?;
    Ok(p.snow)
}
