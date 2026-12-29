//! Another GT1 disc's cars and courses beside the installed game's, as an edition: a disc
//! built on GT1 adds its own to the `gt1` volume and changes nothing the installed game reads. This is the disc's half:
//! it makes each car and course whole and hands it to [`addon::Adder`], which compares it with what is installed and adds
//! what differs as `gt1-<code>~<tag>`. There is no list of discs. Which cars are added is GT4's rule ([`addon::wanted`]):
//! the ones the installed game does not offer, and the ones that look different.
//!
//! A car is its body: SYSTEM.DAT's number, the model pair and the SPEC row of its code. The number is only its place in the
//! disc's list, so a body is first looked for among all installed ones. A body with no SPEC row is not one the disc offers.
//! The arcade bodies (CARCADE.DAT) are copies of the same cars with simpler models and are left out, and so is Special
//! Stage City, which the install makes itself of two of the disc's courses ([`crate::course::splice`]).

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::Error;
use ovol::insert::Decided;
use title_disc::disc::DiscFiles;
use title_disc::addon::{Adder, CarIn, CourseIn, CourseRecords, Installed, Which, With, piece};
use title_disc::edition::{Class, Edition, Item, Outcome, bank_sha, banks_hash};
use ovol::models::records::car::Car;
use ovol::models::records::catalog::CourseLine;
use ovol::models::records::origin::{Sha, Step, Tool};
use ovol::models::records::race_lines::Liner;

use crate::cars::{self, Slot, Sources};
use crate::disc::Gt1Disc;
use crate::install::Tuner;
use crate::{course, parts, records, sound};

/// The tool that made the installed items, at the version an edition can be compared with.
pub fn tool() -> Tool {
    Tool { name: cars::TOOL.into(), version: Some(cars::VERSION) }
}

/// The disc's file an input is in (`CAR.DAT#12`, an entry of it, is in `CAR.DAT`).
fn file_of(input: &str) -> &str {
    input.split('#').next().unwrap_or_default()
}

/// The engine sound sets of the disc's cars: bank pair, and the hash of its banks.
type Sounds = BTreeMap<u32, ((u16, u16), Sha)>;

fn sounds(gt1: &Gt1Disc, disc: &str, src: &Sources) -> (Sounds, Vec<String>) {
    let pairs: BTreeSet<(u16, u16)> = src.db.cars.values().filter_map(|r| sound::banks_of(r)).collect();
    let file = gt1.file(sound::FILE).unwrap_or_default();
    let (sets, notes) = sound::sets(gt1, disc, &pairs);
    let of = |e: &ovol::models::records::engine_sound::EngineSound| {
        banks_hash(e.banks.iter().map(|b| (b.role, bank_sha(&file, b.source.offset))).collect())
    };
    let hashes: BTreeMap<u32, Sha> = sets.iter().map(|(e, _)| (e.set, of(e))).collect();
    let all = pairs.into_iter().filter_map(|p| {
        let n = sound::set_of(p.0, p.1);
        Some((n, (p, *hashes.get(&n)?)))
    });
    (all.collect(), notes)
}

/// A car's facts without its code: what it is compared by.
fn bare(c: &mut Car) {
    if let Some(f) = &mut c.facts {
        f.code = None;
    }
}

/// Builds the edition of disc `gt1` (`disc`: its identity) against the install `stock`, handing each content file to `each`
/// (the cars, the edition's sound sets, the courses, then the disc parts). The catalog and the installed cars' `found_on`
/// are the caller's to write ([`Outcome`]).
pub fn run(
    gt1: &Gt1Disc,
    disc: &str,
    (ed, which): (&Edition, Which),
    stock: &Installed,
    (tune, line, decided): (Tuner<'_>, Liner<'_>, &Decided),
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<Outcome, Error> {
    let step = Step { tool: tool(), settings: Vec::new() };
    let mut add = Adder::new(With { ed, which, step, tune, line: Some(line), always: false, decided }, stock)?;
    let get = |p: &str| gt1.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
    let src = piece("the cars", || Sources::read(gt1, disc, decided));
    let tracks = piece("the courses", || {
        let list = course::list(&get(cars::SYSTEM)?)?;
        Ok((list, get(course::COURSE_DAT)?, get(course::BG_DAT)?))
    });
    let bodies = src.as_ref().map_or(0, |s| s.bodies.len());
    let of = bodies + tracks.as_ref().map_or(0, |t| course::unique(&t.0).len());
    match &src {
        Ok(src) => cars(gt1, disc, src, (ed, of), &mut add, each)?,
        Err(e) => add.out.left_out.push(e.0.clone()),
    }
    match &tracks {
        Ok((list, course_dat, bg_dat)) => {
            for (k, e) in course::unique(list).into_iter().enumerate() {
                each(Item::At(bodies + k, of))?;
                let r = match piece(&format!("course {}", e.name), || course::build(e, course_dat, bg_dat)) {
                    Ok(r) => r,
                    Err(x) => {
                        add.out.left_out.push(x.0);
                        continue;
                    }
                };
                let origin = course::origin(e, disc);
                let line = CourseLine { reverse_of: e.reverse_of(), ..course::course_line(&r.course, &origin) };
                let records = CourseRecords {
                    course: r.course,
                    physics: r.physics,
                    textures: r.tex,
                    cells: r.cells,
                    map: None,
                    classic: None,
                };
                add.course(CourseIn { code: e.name.clone(), records, origin, line, offered: None }, each)?;
            }
        }
        Err(e) => add.out.left_out.push(e.0.clone()),
    }
    // the disc parts: each is one file whole
    let files: BTreeSet<String> = add.inputs.iter().map(|i| file_of(i).to_string()).collect();
    for f in files {
        each(Item::Part(parts::part_id(disc, &f), f.clone(), vec![f]))?;
    }
    Ok(add.finish())
}

/// The disc's bodies: the road cars first, then the race bodies, when it is known which car each belongs to.
fn cars(
    gt1: &Gt1Disc,
    disc: &str,
    src: &Sources,
    (ed, of): (&Edition, usize),
    add: &mut Adder,
    each: &mut dyn FnMut(Item) -> Result<(), Error>,
) -> Result<(), Error> {
    add.read_cars(&bare, &|l, _| l.mass_kg.is_some())?;
    let (sets, notes) = sounds(gt1, disc, src);
    add.out.notes.extend(notes);
    let mut used: BTreeSet<(u16, u16)> = BTreeSet::new();
    // which car each of the disc's bodies is once this edition is in
    let mut is: BTreeMap<String, String> = BTreeMap::new();
    let (road, race): (Vec<usize>, Vec<usize>) = (0..src.bodies.len()).partition(|k| src.road_of(*k).is_none());
    for (done, k) in road.into_iter().chain(race).enumerate() {
        each(Item::At(done, of))?;
        let body = &src.bodies[k];
        let what = format!("car {} ({k})", body.code);
        if records::spec_record(&src.db, &body.code).is_none() {
            add.out.left_out.push(format!("{what}: a body with no SPEC row"));
            continue;
        }
        let mut b = match piece(&what, || src.car(Slot::Body(k))) {
            Ok(b) => b,
            Err(e) => {
                add.out.left_out.push(e.0);
                continue;
            }
        };
        let d = &mut b.car.description;
        d.variant_of = d.variant_of.take().and_then(|road| is.get(&road).cloned());
        let pair = records::car(&src.db, &body.code)?.sound;
        let set = pair.and_then(|p| sets.get(&sound::set_of(p.0, p.1)));
        let sound = match set {
            Some((p, h)) => {
                let id = ovol::models::records::engine_sound::id(sound::PREFIX, sound::set_of(p.0, p.1));
                Some(add.sound(id, *h)?)
            }
            None => None,
        };
        let own = set.filter(|_| sound.as_ref().is_some_and(|s| ed.holds(&s.0))).map(|s| s.0);
        let id = b.car.id.clone();
        let c = CarIn { code: body.code.clone(), car: b.car, textures: b.textures, origin: b.origin, sound };
        let added = add.car(c, &bare, each)?;
        let now = match add.out.lines.last().map(|l| &l.class) {
            Some(Class::Same(other)) => other.clone(),
            _ if added => ed.id(&id),
            _ => id.clone(),
        };
        is.insert(id, now);
        if added {
            used.extend(own);
        }
    }
    if !used.is_empty() {
        let (own, _) = sound::sets(gt1, disc, &used);
        add.inputs.insert(sound::FILE.to_string());
        add.sounds(own, disc, each)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
