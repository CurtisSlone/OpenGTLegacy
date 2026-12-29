//! GT1's content install into the `gt1` volume of an OVol folder. `ovol-install` calls [`run`] when it
//! finds a GT1 disc ([`crate::disc::is_gt1`]); it runs [`install`]:
//!
//! * step 2: every stored disc file as a disc part (an `Origin` and its `Source` entry, source entry `k` = input `k`),
//!   `discs/<id>.ovf`;
//! * steps 3 and 4: every car whole (`Car`, `Origin`, `TexSet`; [`crate::cars`]), `cars/<id>.ovf`, then the
//!   courses whole ([`crate::course`]: Course, Physics, TexSet, Origin, a Cell per cell), `courses/<id>.ovf`, then
//!   the catalog of the cars and courses written, `catalog/catalog.ovf`. A car or course that fails to build is left
//!   out and printed (`N` line); then the events and licenses ([`crate::career`]), `career.ovf`; any course left out makes the install an error after the commit.

use std::collections::BTreeSet;
use std::path::Path;

use ovol::compression::store_many;
use ovol::format::codec::{Codec, encode_blocks};
use ovol::format::{Error, sha256};
use ovol::insert::Decided;
use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use title_disc::career::{Career, put as put_career};
use ovol::io::write::{Installer, Writer};
use ovol::models::container::entry::Stored;
use ovol::models::container::file::Contents;
use ovol::models::container::header::LEVEL_INSTALL;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::{LockNote, VolumeName};
use ovol::models::records::car::Car;
use ovol::models::records::catalog::{CATALOG_FILE, CATALOG_ID, CarLine, Catalog, CourseLine};
use ovol::models::records::engine_sound;
use ovol::models::records::event;
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::race_lines::Liner;
use ovol::models::records::tuning::Tuning;

use crate::career;
use crate::cars::{self, Sources};
use crate::course;
use crate::disc::Gt1Disc;
use crate::parts;
use crate::sound;

/// This tool, as each part's origin names it.
pub const TOOL: &str = "ovol-install gt1disc";
/// Its version: another version makes the parts stale. 2: the course models' faces drawn with their stored front
/// (gap 8: the boards' backs no longer cover their fronts). 3: each road triangle's shade
/// (`Physics.road_shade`, SHADEDATA) from the face's shade class, which the course reader no longer drops. 4: the
/// engine sound records (`EngineSound`, `sound.ovf`, CARSOUND) and each car's `engine_sound`.
pub const VERSION: u32 = 4;

/// A part's origin: this tool, the part's files as inputs, found on `disc` under the part's name.
pub fn origin(disc: &str, part: &str, files: &[(String, Vec<u8>)]) -> Origin {
    Origin {
        made_by: vec![Step {
            tool: Tool {
                name: TOOL.into(),
                version: Some(VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: files
            .iter()
            .map(|(n, _)| Input {
                name: n.clone(),
                sha: None,
            })
            .collect(),
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.to_string(),
            code: part.to_string(),
        }],
    }
}

fn stored(kind: Kind, d: &[u8], bytes: Vec<u8>) -> Stored {
    Stored {
        kind_version: kind.version(),
        bytes,
        unpacked: d.len() as u64,
        sha_unpacked: sha256(d),
    }
}

/// Writes the GT1 disc in `img` into the OVol at `root` ([`install`]: the parts, the cars, the courses, the catalog);
/// `decided` is what the installers take from the `game` volume.
pub fn run(
    img: &Image,
    root: &Path,
    threads: usize,
    (tune, line): (Tuner<'_>, Liner<'_>),
    decided: &Decided,
) -> Result<(), Error> {
    install(img, root, threads, (tune, line, decided), &mut |l| println!("{l}"))
}

/// What gives a car its `tuning` (the generated part options), from the finished car
/// record; None leaves the field empty. The installer passes GT2's measured rule when it finds a GT2 install.
pub type Tuner<'a> = &'a dyn Fn(&Car) -> Option<Tuning>;

fn enc<T: Codec>(kind: Kind, v: &T, what: &str) -> Result<(Kind, Vec<u8>), Error> {
    encode_blocks(v)
        .map(|d| (kind, d))
        .map_err(|e| Error(format!("{what}: {kind:?}: {}", e.0)))
}

/// One content file of typed records under one content ID, each at sub 0. Returns the bytes written.
fn put_records(
    inst: &Installer,
    path: &str,
    id: &str,
    records: &[(Kind, Vec<u8>)],
    threads: usize,
) -> Result<u64, Error> {
    let keyed: Vec<((Kind, Vec<u8>), u32)> = records.iter().map(|r| (r.clone(), 0)).collect();
    put_keyed(inst, path, id, &keyed, threads)
}

/// One content file of typed records under one content ID, each at its sub. Returns the bytes written.
fn put_keyed(
    inst: &Installer,
    path: &str,
    id: &str,
    records: &[((Kind, Vec<u8>), u32)],
    threads: usize,
) -> Result<u64, Error> {
    let refs: Vec<&[u8]> = records.iter().map(|((_, d), _)| d.as_slice()).collect();
    let packed = store_many(&refs, LEVEL_INSTALL, threads).map_err(|e| Error(format!("{path}: {e}")))?;
    let mut c = Contents::new();
    for (((kind, d), sub), bytes) in records.iter().zip(packed) {
        c.insert(
            Key {
                id: id.to_string(),
                kind: kind.tag(),
                sub: *sub,
            },
            stored(*kind, d, bytes),
        );
    }
    inst.put(path, &c).map_err(|e| Error(format!("{path}: {e}")))
}

/// Writes the GT1 disc in `img` into the OVol at `root` (`threads` for packing): every part (a `W` line each), then
/// every car whole and the catalog (a `W` line each, an `N` line per car left out, an `I` summary). `out` gets the
/// lines.
pub fn install(
    img: &Image,
    root: &Path,
    threads: usize,
    (tune, line, decided): (Tuner<'_>, Liner<'_>, &Decided),
    out: &mut dyn FnMut(String),
) -> Result<(), Error> {
    let gt1 = Gt1Disc::open(img)?;
    let disc = parts::identity(&gt1);
    let list = parts::parts(&gt1);
    out(format!("I\tgt1\t{disc}\t{} parts", list.len()));
    let inst = Installer::begin(
        root,
        VolumeName::Gt1,
        Writer::Install,
        &LockNote {
            whole: true,
            ids: Vec::new(),
        },
    )
    .map_err(|e| Error(e.to_string()))?;
    for part in list {
        let id = parts::part_id(&disc, &part);
        let files = parts::part_files(&gt1, &part)?;
        let o = encode_blocks(&origin(&disc, &part, &files)).map_err(|e| Error(format!("{part}: origin: {}", e.0)))?;
        let mut datas: Vec<&[u8]> = vec![&o];
        datas.extend(files.iter().map(|(_, b)| b.as_slice()));
        let packed = store_many(&datas, LEVEL_INSTALL, threads).map_err(|e| Error(format!("{part}: {e}")))?;
        let mut c = Contents::new();
        for (k, (d, bytes)) in datas.iter().zip(packed).enumerate() {
            let (kind, sub) = if k == 0 {
                (Kind::Origin, 0)
            } else {
                (Kind::Source, k as u32 - 1)
            };
            c.insert(
                Key {
                    id: id.clone(),
                    kind: kind.tag(),
                    sub,
                },
                stored(kind, d, bytes),
            );
        }
        let path = format!("discs/{id}.ovf");
        let n = inst.put(&path, &c).map_err(|e| Error(e.to_string()))?;
        out(format!("W\tgt1\t{path}\t{}\t{n}", c.len()));
    }
    menu_record(&inst, &gt1, &disc, threads, out)?;
    let sounds = sound_records(&inst, &gt1, &disc, threads, out)?;
    let cars = car_records(&inst, (&gt1, &disc, decided), &sounds, tune, threads, out)?;
    let (courses, failed) = course_records(&inst, &gt1, &disc, line, threads, out)?;
    career_file(&inst, &gt1, &disc, threads, out)?;
    let catalog = Catalog { cars, courses };
    let n = put_records(
        &inst,
        CATALOG_FILE,
        CATALOG_ID,
        &[enc(Kind::Catalog, &catalog, CATALOG_FILE)?],
        threads,
    )?;
    out(format!("W\tgt1\t{CATALOG_FILE}\t1\t{n}"));
    out(format!(
        "I\tgt1\tcatalog\t{} car lines\t{} course lines",
        catalog.cars.len(),
        catalog.courses.len()
    ));
    inst.commit().map_err(|e| Error(e.to_string()))?;
    // a course left out makes the install an error (after the commit, for the `N` lines to be looked at)
    if !failed.is_empty() {
        return Err(Error(format!(
            "gt1: {} course(s) failed to install (logged N): {}",
            failed.len(),
            failed.join(", ")
        )));
    }
    Ok(())
}

/// The tool that makes the menu art record, as its origin names it.
pub const MENU_TOOL: &str = "ovol-install gt1menu";
/// Its version.
pub const MENU_VERSION: u32 = 1;

/// The menu art: `gt1-menu` (Ui2d and Origin) in `menu.ovf`. Art that does not build is left out (`N` line).
fn menu_record(
    inst: &Installer,
    gt1: &Gt1Disc,
    disc: &str,
    threads: usize,
    out: &mut dyn FnMut(String),
) -> Result<(), Error> {
    let u = match crate::menuart::build(gt1) {
        Ok(u) => u,
        Err(e) => {
            out(format!("N\tgt1\tmenu art: left out: {}", e.0));
            return Ok(());
        }
    };
    let origin = Origin {
        made_by: vec![Step {
            tool: Tool {
                name: MENU_TOOL.into(),
                version: Some(MENU_VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: crate::menuart::inputs(),
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.to_string(),
            code: u.id.clone(),
        }],
    };
    let path = ovol::models::records::ui2d::MENU_FILE;
    let records = [enc(Kind::Ui2d, &u, path)?, enc(Kind::Origin, &origin, path)?];
    let n = put_records(inst, path, &u.id, &records, threads)?;
    out(format!("W\tgt1\t{path}\t{}\t{n}", records.len()));
    out(format!(
        "I\tgt1\tmenu art\t{} images\t{} pieces",
        u.images.len(),
        u.pieces.len()
    ));
    Ok(())
}

/// The events and licenses ([`crate::career`]) in `career.ovf`. Programs that do not have the tables where
/// they are looked for leave these out and keep the rest of the install (`N` line).
fn career_file(
    inst: &Installer,
    gt1: &Gt1Disc,
    disc: &str,
    threads: usize,
    out: &mut dyn FnMut(String),
) -> Result<(), Error> {
    let r = match career::CareerTables::read(gt1).and_then(|t| career::career_records(&t)) {
        Ok(r) => r,
        Err(e) => {
            out(format!("N\tgt1\tevents and licenses: left out: {}", e.0));
            return Ok(());
        }
    };
    let origin = |id: &str| Origin {
        made_by: vec![Step {
            tool: Tool {
                name: cars::TOOL.into(),
                version: Some(cars::VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: career::INPUTS
            .iter()
            .map(|n| Input {
                name: (*n).into(),
                sha: None,
            })
            .collect(),
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.to_string(),
            code: id.to_string(),
        }],
    };
    let all = Career {
        events: &r.events,
        licenses: &r.licenses,
        awards: &[],
    };
    let (n, size) = put_career(inst, all, &origin, threads).map_err(|e| Error(e.to_string()))?;
    out(format!("W\tgt1\t{}\t{n}\t{size}", event::FILE));
    out(format!("I\tgt1\tcareer\t{} events\t{} licenses", r.events.len(), r.licenses.len()));
    Ok(())
}

/// Steps 3 and 4: every car whole; returns their catalog lines, sorted by content ID.
fn car_records(
    inst: &Installer,
    (gt1, disc, decided): (&Gt1Disc, &str, &Decided),
    sounds: &BTreeSet<String>,
    tune: Tuner<'_>,
    threads: usize,
    out: &mut dyn FnMut(String),
) -> Result<Vec<CarLine>, Error> {
    let src = Sources::read(gt1, disc, decided)?;
    let (mut lines, mut left_out) = (Vec::new(), 0);
    for slot in src.slots()? {
        let item = match src.car(slot) {
            Ok(i) => i,
            Err(e) => {
                out(format!("N\tgt1\t{}: left out: {}", slot.id(), e.0));
                left_out += 1;
                continue;
            }
        };
        let mut item = item;
        if let Some(r) = item.car.engine_sound.take_if(|r| !sounds.contains(&r.part)) {
            out(format!("N\tgt1\t{}: engine sound {}: not written", item.car.id, r.part));
        }
        item.car.tuning = tune(&item.car);
        let id = &item.car.id;
        let path = format!("cars/{id}.ovf");
        let records = [
            enc(Kind::Car, &item.car, &path)?,
            enc(Kind::Origin, &item.origin, &path)?,
            enc(Kind::TexSet, &item.textures, &path)?,
        ];
        let n = put_records(inst, &path, id, &records, threads)?;
        out(format!("W\tgt1\t{path}\t{}\t{n}", records.len()));
        lines.push(cars::car_line(&item.car, &item.origin));
    }
    out(format!("I\tgt1\tcars\t{} written\t{left_out} left out", lines.len()));
    Ok(cars::catalog(lines).cars)
}

/// The engine sound records (CARSOUND): one per (engine, exhaust) bank pair the cars' SPEC rows name, with its
/// `Origin`, in `sound.ovf` (crate::sound). Returns the IDs written.
fn sound_records(
    inst: &Installer,
    gt1: &Gt1Disc,
    disc: &str,
    threads: usize,
    out: &mut dyn FnMut(String),
) -> Result<BTreeSet<String>, Error> {
    let db = crate::rows::open(gt1)?;
    let pairs: BTreeSet<(u16, u16)> = db.cars.values().filter_map(|r| sound::banks_of(r)).collect();
    let (sets, notes) = sound::sets(gt1, disc, &pairs);
    for n in notes {
        out(format!("N\tgt1\t{n}"));
    }
    let mut ids = BTreeSet::new();
    if sets.is_empty() {
        return Ok(ids);
    }
    let path = engine_sound::FILE;
    let mut records = Vec::new();
    for (es, files) in &sets {
        let origin = Origin {
            made_by: vec![Step {
                tool: Tool {
                    name: TOOL.into(),
                    version: Some(VERSION),
                },
                settings: Vec::new(),
            }],
            inputs: files
                .iter()
                .map(|f| Input {
                    name: f.clone(),
                    sha: None,
                })
                .collect(),
            parts: Vec::new(),
            found_on: vec![Found {
                disc: disc.to_string(),
                code: es.id.clone(),
            }],
        };
        records.push((
            es.id.clone(),
            enc(Kind::EngineSound, es, path)?,
            enc(Kind::Origin, &origin, path)?,
        ));
        ids.insert(es.id.clone());
    }
    let refs: Vec<&[u8]> = records
        .iter()
        .flat_map(|(_, a, b)| [a.1.as_slice(), b.1.as_slice()])
        .collect();
    let packed = store_many(&refs, LEVEL_INSTALL, threads).map_err(|e| Error(format!("{path}: {e}")))?;
    let mut c = Contents::new();
    let mut packed = packed.into_iter();
    for (id, a, b) in &records {
        for (kind, d) in [a, b] {
            let bytes = packed.next().ok_or_else(|| Error(format!("{path}: store: short")))?;
            c.insert(
                Key {
                    id: id.clone(),
                    kind: kind.tag(),
                    sub: 0,
                },
                stored(*kind, d, bytes),
            );
        }
    }
    let n = inst.put(path, &c).map_err(|e| Error(e.to_string()))?;
    out(format!("W\tgt1\t{path}\t{}\t{n}", c.len()));
    let banks: usize = sets.iter().map(|(e, _)| e.banks.len()).sum();
    out(format!("I\tgt1\tengine sound\t{} sets, {banks} banks", sets.len()));
    Ok(ids)
}

/// Step 4 for courses: every course of SYSTEM.DAT's list and Special Stage City ([`crate::course::splice`]) whole (`courses/<id>.ovf`: Course, Physics, TexSet,
/// RaceLines, Origin, a Cell per cell at sub `k`), one at a time; a course that fails is left out (`N` line). Returns their
/// catalog lines, sorted by content ID, and the IDs of the courses left out.
fn course_records(
    inst: &Installer,
    gt1: &Gt1Disc,
    disc: &str,
    line: Liner<'_>,
    threads: usize,
    out: &mut dyn FnMut(String),
) -> Result<(Vec<CourseLine>, Vec<String>), Error> {
    let get = |p: &str| gt1.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
    let (system, course_dat, bg_dat) = (get(cars::SYSTEM)?, get(course::COURSE_DAT)?, get(course::BG_DAT)?);
    let list = course::list(&system)?;
    let (mut lines, mut left_out) = (Vec::new(), Vec::new());
    let put = |r: course::CourseRecords, mut origin: Origin, out: &mut dyn FnMut(String)| -> Result<CourseLine, Error> {
        let id = &r.course.id;
        let path = format!("courses/{id}.ovf");
        let raced = line(&r.physics).map_err(|x| out(format!("N\tgt1\t{id}: no racing lines: {x}"))).ok();
        origin.made_by.extend(raced.iter().map(|l| l.step()));
        let mut records = vec![
            (enc(Kind::Course, &r.course, &path)?, 0),
            (enc(Kind::Physics, &r.physics, &path)?, 0),
            (enc(Kind::TexSet, &r.tex, &path)?, 0),
            (enc(Kind::Origin, &origin, &path)?, 0),
        ];
        if let Some(l) = &raced {
            records.push((enc(Kind::RaceLines, l, &path)?, 0));
        }
        for c in &r.cells {
            records.push((enc(Kind::Cell, c, &path)?, c.index));
        }
        let n = put_keyed(inst, &path, id, &records, threads)?;
        out(format!("W\tgt1\t{path}\t{}\t{n}", records.len()));
        if r.texture_misses > 0 {
            out(format!(
                "I\tgt1\t{id}: {} faces drawn untextured (texels in no TIM)",
                r.texture_misses
            ));
        }
        Ok(course::course_line(&r.course, &origin))
    };
    let entries = course::unique(&list);
    for e in &entries {
        let id = e.id();
        match course::build(e, &course_dat, &bg_dat) {
            Ok(r) => lines.push(CourseLine { reverse_of: e.reverse_of(), ..put(r, course::origin(e, disc), out)? }),
            Err(x) => {
                out(format!("N\tgt1\t{id}: left out: {}", x.0));
                left_out.push(id);
            }
        }
    }
    // the course made of two of them
    let recipe = &course::splice::CITY;
    let made = recipe.sources.map(|id| entries.iter().find(|e| e.id() == id).copied());
    let made = match made {
        [Some(a), Some(b)] => [a, b]
            .map(|e| course::read(e, &course_dat, &bg_dat))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .and_then(|p| p.try_into().map_err(|_| Error("two courses".into())))
            .and_then(|p| course::splice::splice(recipe, p))
            .and_then(|(p, left)| Ok((course::finish(p)?, left, course::splice::origin([a, b], disc)))),
        _ => Err(Error("its courses are not in this image".into())),
    };
    match made {
        Ok((r, left, origin)) => {
            lines.push(put(r, origin, out)?);
            out(format!(
                "I\tgt1\t{}: {} objects and {} faces left off the other course's road, {} faces of signs, {} objects never seen from it",
                recipe.id, left.on_road, left.faces, left.signs, left.unseen
            ));
        }
        Err(x) => {
            out(format!("N\tgt1\t{}: left out: {}", recipe.id, x.0));
            left_out.push(recipe.id.into());
        }
    }
    lines.sort_by(|a, b| a.id.cmp(&b.id));
    out(format!(
        "I\tgt1\tcourses\t{} written\t{} left out",
        lines.len(),
        left_out.len()
    ));
    Ok((lines, left_out))
}
