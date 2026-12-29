//! Another GT3 disc's cars and courses beside the installed game's, as an edition: a disc
//! built on GT3 adds its own to the `gt3` volume and changes nothing the installed game reads. This is the disc's half:
//! it makes each car and course whole and hands it to [`addon::Adder`], which compares it with what is installed and adds
//! what differs as `gt3-<code>~<tag>`. There is no list of discs. Which cars are added is GT4's rule ([`addon::wanted`]):
//! the ones the installed game does not offer, and the ones that look different.
//!
//! A car file with no row in the car database is a model the disc does not offer; it is left out.

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::insert::Decided;
use title_disc::addon::{self, Adder, Banks, CarIn, CourseIn, CourseRecords, Installed, Which, With, piece};
use title_disc::edition::{Edition, Item, Outcome};
use ovol::models::records::car::Car;
use ovol::models::records::catalog::{CourseLine, Region, SourceFacts};
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::race_lines::Liner;

use crate::data::{self, CarData, CourseFacts, Paramdb};
use crate::draw::car::CarDrawing;
use crate::install::{self, DATA_TOOL, DATA_VERSION, Tuner};
use crate::names::CourseNames;
use crate::vol::{Gt3Disc, Inflated};
use crate::{course, draw, parts};

/// The tool that made the installed items, at the version an edition can be compared with.
pub fn tool() -> Tool {
    Tool { name: DATA_TOOL.into(), version: Some(DATA_VERSION) }
}

/// One car of the disc whole (None: no row in the car database); its files as its origin names them.
fn car(gt3: &Gt3Disc, dbs: &[Paramdb], m: &str) -> Result<Option<(CarData, CarDrawing, Vec<String>)>, Error> {
    let Some(d) = data::car(dbs, m)? else { return Ok(None) };
    let (day_name, eve_name) = (format!("cars/day/{m}"), format!("cars/eve/{m}"));
    let day = parts::contents(gt3, &day_name)?;
    let eve = gt3.members.contains_key(&eve_name).then(|| parts::contents(gt3, &eve_name)).transpose()?;
    let drawing = draw::car::car(&day, eve.as_deref(), data::axles(dbs, m), data::ride_height(dbs, m))?;
    let mut inputs = vec![day_name];
    if eve.is_some_and(|b| !b.is_empty()) {
        inputs.push(eve_name);
    }
    inputs.extend(data::DATABASES.iter().find(|x| x.0 == d.from.0).map(|x| x.1.to_string()));
    inputs.extend(d.names_from.iter().map(|f| f.to_string()));
    Ok(Some((d, drawing, inputs)))
}

/// Builds the edition of disc `gt3` (`disc`: its identity, `listing`: [`parts::parts`]) against the install `stock`,
/// handing each content file to `each` (the cars, the courses, the edition's sound sets, then the disc parts). The catalog
/// and the installed cars' `found_on` are the caller's to write ([`Outcome`]).
pub fn run(
    gt3: &Gt3Disc,
    disc: &str,
    listing: &BTreeMap<String, Vec<String>>,
    (ed, which): (&Edition, Which),
    stock: &Installed,
    (tune, line, decided): (Tuner<'_>, Liner<'_>, &Decided),
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<Outcome, Error> {
    let part_of: BTreeMap<String, String> =
        listing.iter().flat_map(|(p, files)| files.iter().map(|n| (n.clone(), p.clone()))).collect();
    let mut banks = Banks::new(crate::sound::PREFIX, part_of.keys());
    let step = Step { tool: tool(), settings: Vec::new() };
    let with = With { ed, which, step: step.clone(), tune, line: Some(line), always: false, decided };
    let mut add = Adder::new(with, stock)?;
    let dbs = piece("the car database", || data::paramdbs(&Inflated(gt3))).unwrap_or_else(|e| {
        add.out.left_out.push(e.0);
        Vec::new()
    });
    let cars = if dbs.is_empty() { Vec::new() } else { parts::cars(gt3) };
    let tracks = parts::courses(gt3);
    let (mut at, of) = (0, cars.len() + tracks.len());
    if !cars.is_empty() {
        add.read_cars(&|_| {}, &|l, _| l.mass_kg.is_some())?;
    }
    for m in &cars {
        each(Item::At(at, of))?;
        at += 1;
        let (d, drawing, inputs) = match piece(&format!("car {m}"), || car(gt3, &dbs, m)) {
            Ok(Some(b)) => b,
            Ok(None) => {
                add.out.left_out.push(format!("car {m}: a model with no row in the disc's car database"));
                continue;
            }
            Err(e) => {
                add.out.left_out.push(e.0);
                continue;
            }
        };
        let sound = match d.sound_set {
            Some(n) => banks.set(n, &mut add, &|f| parts::file(gt3, f).ok())?,
            None => None,
        };
        if let (Some(n), None) = (d.sound_set, &sound) {
            add.out.notes.push(format!("car {m}: engine sound set {n} is not on the disc: no engine sound"));
        }
        let own = d.sound_set.filter(|_| sound.as_ref().is_some_and(|s| ed.holds(&s.0)));
        let car = Car {
            id: d.id,
            description: d.description,
            spec: d.spec,
            rows: data::row_refs(&dbs, m),
            tuning: None,
            engine_sound: None,
            visual: drawing.visual,
            paint_lighting: drawing.paint_lighting,
            draw: None,
            facts: d.facts,
            paint_swatches: None,
        };
        let origin = Origin {
            made_by: vec![step.clone()],
            inputs: inputs.into_iter().map(|name| Input { name, sha: None }).collect(),
            parts: Vec::new(),
            found_on: vec![Found { disc: disc.to_string(), code: m.clone() }],
        };
        if add.car(CarIn { code: m.clone(), car, textures: drawing.textures, origin, sound }, &|_| {}, each)? {
            banks.used.extend(own);
        }
    }

    let had = addon::sources(stock.vol, &parts::part_id(&stock.disc, ""));
    let names = CourseNames::read(&Inflated(gt3));
    add.out.notes.extend(names.notes.iter().map(|n| format!("course names: {n}")));
    for n in &tracks {
        each(Item::At(at, of))?;
        at += 1;
        let id = data::course_id(n);
        let file = format!("courses/EU/{n}");
        let built = piece(&format!("course {n}"), || {
            let stored = vec![(file.clone(), parts::file(gt3, &file)?)];
            let installed = stock.catalog.courses.iter().any(|c| c.id == id);
            if installed && addon::same_sources(&had, &stored) {
                return Ok(None);
            }
            course::course(&id, parts::contents(gt3, &file)?).map(Some)
        });
        let mut b = match built {
            Ok(Some(b)) => b,
            Ok(None) => {
                add.same_course(n, &id);
                continue;
            }
            Err(e) => {
                add.out.left_out.push(e.0);
                continue;
            }
        };
        b.course.names = names.names(n);
        let mut origin = install::course_origin(disc, n);
        origin.inputs.extend(names.sources(n).into_iter().map(|name| Input { name, sha: None }));
        let facts = CourseFacts::of(&b.physics, n, &tracks);
        let line = CourseLine {
            id,
            names: b.course.names.clone(),
            length_m: b.course.length_m,
            layout: facts.layout,
            surface: facts.surface,
            reverse_of: facts.reverse_of,
            source: SourceFacts { edition_of: None, region: Region::of_serial(disc) },
        };
        let records = CourseRecords {
            course: b.course,
            physics: b.physics,
            textures: b.tex,
            cells: b.cells,
            map: None,
            classic: None,
        };
        add.course(CourseIn { code: n.clone(), records, origin, line, offered: None }, each)?;
    }
    add.files(&banks, (disc, &part_of), parts::part_id, &|n| parts::file(gt3, n).ok(), each)?;
    Ok(add.finish())
}
