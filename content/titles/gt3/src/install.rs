//! The content installer's GT3 steps: step 2 stores every file of the disc as disc parts ([`crate::parts`]:
//! an `Origin` and its `Source` entries, source entry `k` = input `k`) in the `GT3` volume of an OVol folder.
//! Step 4 then writes each car whole, one at a time (`cars/<id>.ovf`): the car record with step 3's spec and
//! description ([`crate::data`]), its row references and its drawing ([`crate::draw`]), the texture set and an
//! `Origin`; then each course whole (`courses/<id>.ovf`: the course head, its physics, a cell per sub, the texture
//! set and an `Origin`, [`crate::course`]); then the events, licenses and awards (`career.ovf`,
//! [`crate::career`]); then the catalog of the cars and courses written
//! (`catalog/catalog.ovf`). A car or course whose data or drawing fails is left out and logged `N`; any course left
//! out makes the install an error after the commit ([`failed_courses`]).

use std::collections::BTreeMap;
use std::path::Path;

use ovol::compression::store_many;
use ovol::format::codec::encode_blocks;
use ovol::format::sha256;
use title_disc::image::Image;
use title_disc::career::{Career, put as put_career};
use ovol::io::write::{Installer, Writer};
use ovol::models::container::entry::Stored;
use ovol::models::container::file::Contents;
use ovol::models::container::header::LEVEL_INSTALL;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::{LockNote, VolumeName};
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::race_lines::Liner;

use ovol::insert::{Decided, Entry, Field, Inserts};
use ovol::models::records::car::{Car, Description};
use ovol::models::records::catalog::CATALOG_ID;
use ovol::models::records::course::Course;
use ovol::models::records::engine_sound;
use ovol::models::records::event;
use ovol::models::records::model::SoundRef;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::tuning::Tuning;

use crate::career;
use crate::course;
use crate::data::{self, CourseFacts};
use crate::draw;
use crate::names::CourseNames;
use crate::parts;
use crate::vol::{Gt3Disc, Inflated};

/// This tool, as each part's origin names it.
pub const TOOL: &str = "ovol-install gt3disc";
/// Its version: another version makes the parts stale.
pub const VERSION: u32 = 1;
/// The data and drawing step, as each car's origin names it.
pub const DATA_TOOL: &str = "ovol-install gt3data";
/// Its version. 2: car names, short names, grade, maker, year and price (`crate::data::describe`, the car layout).
/// 3: the body seated at the ride height, the hubs inset (`crate::draw::view::seat`).
/// 4: the insert facts' car makers applied (`assets/insert/gt3.yaml`: pd0011, pd0012, fo0024, ni0120).
/// 5: the spec fixes: downforce front and rear, the track (tread less twice the hub
/// inset), the stock turbo row, fuel cut and shift rpm, stabilizers, AWD type, and the race body in `Car.facts`.
/// 6: the course's time of day (`Course.time`, from `Env0`'s flags).
/// 7: the course look (`Course.look`): each material's light, the lit packets under their own materials
/// with their normals.
/// 9 (8 is CARPASS's): the course draw facts: each chunk's own alpha test (`#Toff`, `#Tfb`, `#Tsky`,
/// `#Tg`/`#Te` cut marks on course materials) and the coplanar layers of the course model's faces
/// (`Cell.draw`, ovol `layers`).
/// 10: each course material's wrap from its texture's GS CLAMP register (COURSEWRAP; 0 and 3 repeat).
/// 11: each road triangle's shade (`Physics.road_shade`, SHADEDATA: the GTRW vertices' A and B words) and the
/// course's shade levels (`Course.sky_light`, `Env0` +0xAB0..+0xACC).
/// 12: course packets every pixel of which fails the chunk's alpha test (AFAIL KEEP) left out (POPFIX: night light
/// shafts drawn as white boxes).
/// 13: course faces culled as GT3's node programs cull them (GT3PLATES): the packets of meshes every draw culls
/// (ops 0x2D / 0x2E) on single-sided material copies (`#C`), the rest two sided.
/// 14: the engine sound sets as `EngineSound` records in `sound.ovf` (CARSOUND, `crate::sound`) and each car's
/// `engine_sound` naming its set (`Gt3Engine.sound_id`).
/// 15: each car's `tuning`, GT2's 50 shop items as generated part options,
/// written when the installer finds a GT2 install, else None.
/// 16: the events, licenses and awards as `Event`, `License` and `Award` records in `career.ovf` (`crate::career`).
/// 17: each course's finished racing lines (`RaceLines`, `systems/course`'s rules).
/// 18: the walls' feet on the road beside them (`Physics::seat_walls`: Seattle stores 2.2 km of them up to 4.6 m over
/// it, and cars drove through).
/// Each car material's wrap from its texture's GS CLAMP register, as the courses' (a body half that repeats one picture).
/// 19: car faces culled as GT3's node programs cull them (`Material.double_sided` false on them): a part's black back
/// plate lies on the part's own corners, and drawn from both sides the two fought (the Vanquish's number plate).
pub const DATA_VERSION: u32 = 19;

/// What gives a car its `tuning` (the generated part options), from the finished car record; None leaves the
/// field empty. The installer passes GT2's measured rule when it finds a GT2 install.
pub type Tuner<'a> = &'a dyn Fn(&Car) -> Option<Tuning>;
/// The step that makes the menu art record, as its origin names it.
pub const MENU_TOOL: &str = "ovol-install gt3menu";
/// Its version: another version makes the record stale. 2: the Tune Shop's photos, drawings and icons, for GT Auto
/// (`shop.*`).
pub const MENU_VERSION: u32 = 2;
/// The fields GT3's facts may set (courses' layouts, cars' makers, notes on either).
pub const INSERT_FIELDS: [Field; 3] = [Field::Layout, Field::Maker, Field::Note];

/// GT3's insert facts (`assets/insert/gt3.yaml` in the `game` volume) for `courses` and `cars` (content IDs on
/// the disc), and a line for each fact about an item the disc does not have. Only [`INSERT_FIELDS`], `layout` only on
/// a course, `maker` only on a car: errors name the file and line.
pub fn inserts(decided: &Decided, courses: &[String], cars: &[String]) -> Result<(Inserts, Vec<String>), String> {
    let mut ins = decided.inserts("gt3").map_err(|e| e.0)?;
    ins.only(&INSERT_FIELDS).map_err(|e| e.0)?;
    let gone = ins.keep_known(|id| courses.iter().chain(cars).any(|c| c == id));
    let bad: Vec<String> = ins
        .entries
        .iter()
        .filter(|e| match e.field {
            Field::Layout => !courses.contains(&e.id),
            Field::Maker => !cars.contains(&e.id),
            _ => false,
        })
        .map(|e| format!("{}: {} is not a field of {}", ins.mark(e), e.field.name(), e.id))
        .collect();
    if bad.is_empty() { Ok((ins, gone)) } else { Err(bad.join("; ")) }
}

/// Raw bytes read before they are packed.
const BATCH: usize = 256 << 20;

/// The menu art: `gt3-menu` (Ui2d and Origin) in `menu.ovf`. Art that does not build is left out (`N` line).
fn menu(
    gt3: &Gt3Disc,
    disc: &str,
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<(), String> {
    let u = match crate::menuart::build(gt3) {
        Ok(u) => u,
        Err(e) => {
            log(format!("N\tgt3\tmenu art: left out: {}", e.0));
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
    let key = |kind: Kind| Key {
        id: u.id.clone(),
        kind: kind.tag(),
        sub: 0,
    };
    let mut c = Contents::new();
    let b = encode_blocks(&u).map_err(|e| format!("{}: ui2d: {}", u.id, e.0))?;
    entry(&mut c, key(Kind::Ui2d), Kind::Ui2d, &b, threads)?;
    let b = encode_blocks(&origin).map_err(|e| format!("{}: origin: {}", u.id, e.0))?;
    entry(&mut c, key(Kind::Origin), Kind::Origin, &b, threads)?;
    let path = ovol::models::records::ui2d::MENU_FILE;
    let n = inst.put(path, &c).map_err(|e| e.to_string())?;
    log(format!("W\tgt3\t{path}\t{}\t{n}", c.len()));
    log(format!(
        "I\tgt3\tmenu art\t{} images\t{} pieces",
        u.images.len(),
        u.pieces.len()
    ));
    Ok(())
}

fn stored(kind: Kind, d: &[u8], bytes: Vec<u8>) -> Stored {
    Stored {
        kind_version: kind.version(),
        bytes,
        unpacked: d.len() as u64,
        sha_unpacked: sha256(d),
    }
}

/// Stores the disc in `img` (GT3: `GT3.VOL`) as disc parts in the OVol folder `root`; `log` gets one line per part
/// (`I` the disc, `W` a part file written). `decided` is what the installers take from the `game` volume.
pub fn install(
    img: &Image,
    root: &Path,
    threads: usize,
    (tune, line, decided): (Tuner<'_>, Liner<'_>, &Decided),
    log: &mut dyn FnMut(String),
) -> Result<(), String> {
    let gt3 = Gt3Disc::open(img).map_err(|e| e.0)?;
    let disc = parts::identity(&gt3).map_err(|e| e.0)?;
    let all = parts::parts(&gt3);
    let course_ids: Vec<String> = parts::courses(&gt3).iter().map(|n| data::course_id(n)).collect();
    let car_ids: Vec<String> = parts::cars(&gt3).iter().map(|m| data::car_id(m)).collect();
    let (ins, gone) = inserts(decided, &course_ids, &car_ids)?;
    log(format!(
        "I\tgt3\t{disc}\t{} members, {} parts",
        gt3.members.len(),
        all.len()
    ));
    for g in gone {
        log(format!("N\tgt3\t{g}"));
    }
    let inst = Installer::begin(
        root,
        VolumeName::Gt3,
        Writer::Install,
        &LockNote {
            whole: true,
            ids: Vec::new(),
        },
    )
    .map_err(|e| e.to_string())?;
    for (part, names) in &all {
        let id = parts::part_id(&disc, part);
        let origin = Origin {
            made_by: vec![Step {
                tool: Tool {
                    name: TOOL.into(),
                    version: Some(VERSION),
                },
                settings: Vec::new(),
            }],
            inputs: names
                .iter()
                .map(|n| Input {
                    name: n.clone(),
                    sha: None,
                })
                .collect(),
            parts: Vec::new(),
            found_on: vec![Found {
                disc: disc.clone(),
                code: part.clone(),
            }],
        };
        let o = encode_blocks(&origin).map_err(|e| format!("{part}: origin: {}", e.0))?;
        let mut c = Contents::new();
        let key = |kind: Kind, sub: u32| Key {
            id: id.clone(),
            kind: kind.tag(),
            sub,
        };
        let packed = store_many(&[&o], LEVEL_INSTALL, threads).map_err(|e| format!("{part}: {e}"))?;
        for p in packed {
            c.insert(key(Kind::Origin, 0), stored(Kind::Origin, &o, p));
        }
        // the files in batches, each packed and its raw bytes dropped
        let mut k = 0u32;
        let mut batch: Vec<Vec<u8>> = Vec::new();
        let mut size = 0usize;
        let flush = |batch: &mut Vec<Vec<u8>>, c: &mut Contents, k: &mut u32| -> Result<(), String> {
            let refs: Vec<&[u8]> = batch.iter().map(Vec::as_slice).collect();
            let packed = store_many(&refs, LEVEL_INSTALL, threads).map_err(|e| format!("{part}: {e}"))?;
            for (d, p) in batch.iter().zip(packed) {
                c.insert(key(Kind::Source, *k), stored(Kind::Source, d, p));
                *k += 1;
            }
            batch.clear();
            Ok(())
        };
        for n in names {
            let b = parts::file(&gt3, n).map_err(|e| format!("{part}: {}", e.0))?;
            size += b.len();
            batch.push(b);
            if size >= BATCH {
                flush(&mut batch, &mut c, &mut k)?;
                size = 0;
            }
        }
        flush(&mut batch, &mut c, &mut k)?;
        let path = format!("discs/{id}.ovf");
        let n = inst.put(&path, &c).map_err(|e| e.to_string())?;
        log(format!("W\tgt3\t{path}\t{}\t{n}", c.len()));
    }
    menu(&gt3, &disc, &inst, threads, log)?;
    let sounds = sound_sets(&gt3, &disc, &all, &inst, threads, log)?;
    let cars = cars(&gt3, &disc, &ins, (&sounds, tune), &inst, threads, log)?;
    let (courses, failed) = courses(&gt3, &disc, (&ins, line), &inst, threads, log)?;
    career_file(&gt3, &disc, &inst, threads, log)?;
    catalog(&gt3, &cars, &courses, &inst, threads, log)?;
    inst.commit().map_err(|e| e.to_string())?;
    failed_courses("gt3", &failed)
}

/// The events, licenses and awards ([`crate::career`]) in `career.ovf`. Tables that do not read keep the rest of the
/// install (`N` line).
fn career_file(
    gt3: &Gt3Disc,
    disc: &str,
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<(), String> {
    let (t, r) = match career::CareerTables::read(gt3).and_then(|t| career::career_records(&t).map(|r| (t, r))) {
        Ok(x) => x,
        Err(e) => {
            log(format!("N\tgt3\tevents and licenses: left out: {}", e.0));
            return Ok(());
        }
    };
    let inputs: Vec<Input> = t
        .inputs
        .into_iter()
        .map(|name| Input { name, sha: None })
        .collect();
    let origin = |id: &str| Origin {
        made_by: vec![Step {
            tool: Tool {
                name: DATA_TOOL.into(),
                version: Some(DATA_VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: inputs.clone(),
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.to_string(),
            code: id.to_string(),
        }],
    };
    let all = Career {
        events: &r.events,
        licenses: &r.licenses,
        awards: &r.awards,
    };
    let (n, size) = put_career(inst, all, &origin, threads).map_err(|e| e.to_string())?;
    log(format!("W\tgt3\t{}\t{n}\t{size}", event::FILE));
    log(format!(
        "I\tgt3\tcareer\t{} events\t{} licenses\t{} awards",
        r.events.len(),
        r.licenses.len(),
        r.awards.len()
    ));
    Ok(())
}

/// An error naming the courses left out (`failed`), so an install that lost any course does not end as a success
/// (the volume is committed with the rest, for the log's `N` lines to be looked at).
pub fn failed_courses(title: &str, failed: &[String]) -> Result<(), String> {
    if failed.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{title}: {} course(s) failed to install (logged N): {}",
        failed.len(),
        failed.join(", ")
    ))
}

/// The engine sound sets (CARSOUND) as `EngineSound` records with their origins in `sound.ovf`; the set ids
/// written and their records' IDs, for the cars.
fn sound_sets(
    gt3: &Gt3Disc,
    disc: &str,
    all: &BTreeMap<String, Vec<String>>,
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<BTreeMap<u32, String>, String> {
    let (sets, notes) = engine_sound::sets(
        all,
        &|p| parts::part_id(disc, p),
        &|n| parts::file(gt3, n).ok(),
        crate::sound::PREFIX,
    );
    for n in notes {
        log(format!("N\tgt3\t{n}"));
    }
    let mut ids = BTreeMap::new();
    if sets.is_empty() {
        return Ok(ids);
    }
    let mut c = Contents::new();
    let banks: usize = sets.iter().map(|(e, _)| e.banks.len()).sum();
    for (es, files) in &sets {
        let origin = Origin {
            made_by: vec![Step {
                tool: Tool {
                    name: DATA_TOOL.into(),
                    version: Some(DATA_VERSION),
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
        let key = |kind: Kind| Key {
            id: es.id.clone(),
            kind: kind.tag(),
            sub: 0,
        };
        let b = encode_blocks(es).map_err(|e| format!("{}: {}", es.id, e.0))?;
        entry(&mut c, key(Kind::EngineSound), Kind::EngineSound, &b, threads)?;
        let b = encode_blocks(&origin).map_err(|e| format!("{}: origin: {}", es.id, e.0))?;
        entry(&mut c, key(Kind::Origin), Kind::Origin, &b, threads)?;
        ids.insert(es.set, es.id.clone());
    }
    let path = engine_sound::FILE;
    let n = inst.put(path, &c).map_err(|e| e.to_string())?;
    log(format!("W\tgt3\t{path}\t{}\t{n}", c.len()));
    log(format!("I\tgt3\tengine sound\t{} sets, {banks} banks", sets.len()));
    Ok(ids)
}

/// One record's packed entry under `key`.
fn entry(c: &mut Contents, key: Key, kind: Kind, d: &[u8], threads: usize) -> Result<(), String> {
    let p = store_many(&[d], LEVEL_INSTALL, threads)
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
        .ok_or("store: nothing packed")?;
    c.insert(key, stored(kind, d, p));
    Ok(())
}

/// Step 4, cars: each car whole (car record, texture set, origin) in `cars/<id>.ovf`, one at a time. A car whose
/// drawing does not build is left out (logged `N`). `sounds` are the engine sound sets written, `tune` gives each
/// finished car its part options. The cars written, for the catalog.
fn cars(
    gt3: &Gt3Disc,
    disc: &str,
    ins: &Inserts,
    (sounds, tune): (&BTreeMap<u32, String>, Tuner<'_>),
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<Vec<data::CarData>, String> {
    let dbs = data::paramdbs(&Inflated(gt3)).map_err(|e| e.0)?;
    let mut written = Vec::new();
    for m in parts::cars(gt3) {
        let id = data::car_id(&m);
        let day = parts::contents(gt3, &format!("cars/day/{m}")).map_err(|e| e.0)?;
        let eve_name = format!("cars/eve/{m}");
        let eve = if gt3.members.contains_key(&eve_name) {
            Some(parts::contents(gt3, &eve_name).map_err(|e| e.0)?)
        } else {
            None
        };
        let drawing = match draw::car::car(&day, eve.as_deref(), data::axles(&dbs, &m), data::ride_height(&dbs, &m)) {
            Ok(d) => d,
            Err(e) => {
                log(format!("N\tgt3\t{id}\tdrawing: {}", e.0));
                continue;
            }
        };
        drop(day);
        let cd = data::car(&dbs, &m).map_err(|e| e.0)?;
        let rows = data::row_refs(&dbs, &m);
        let mut inputs = vec![Input {
            name: format!("cars/day/{m}"),
            sha: None,
        }];
        if eve.as_ref().is_some_and(|b| !b.is_empty()) {
            inputs.push(Input {
                name: eve_name,
                sha: None,
            });
        }
        drop(eve);
        if let Some(c) = &cd
            && let Some(f) = data::DATABASES.iter().find(|d| d.0 == c.from.0)
        {
            inputs.push(Input {
                name: f.1.into(),
                sha: None,
            });
        }
        if let Some(c) = &cd {
            inputs.extend(c.names_from.iter().map(|f| Input {
                name: (*f).into(),
                sha: None,
            }));
        }
        let mut origin = Origin {
            made_by: vec![Step {
                tool: Tool {
                    name: DATA_TOOL.into(),
                    version: Some(DATA_VERSION),
                },
                settings: Vec::new(),
            }],
            inputs,
            parts: Vec::new(),
            found_on: vec![Found {
                disc: disc.to_string(),
                code: m.clone(),
            }],
        };
        let (spec, mut description) = cd.as_ref().map_or_else(
            || (CarSpec::default(), Description::default()),
            |c| (c.spec.clone(), c.description.clone()),
        );
        // the insertion file's entries, the car's last step (maker: the description; note: the origin only)
        let applied: Vec<&Entry> = ins.of(&id).collect();
        for e in &applied {
            if e.field == Field::Maker {
                description.maker = Some(e.value.clone());
            }
            log(format!(
                "N\tgt3\t{id}\t{} = {} ({})",
                e.field.name(),
                e.value,
                ins.mark(e)
            ));
        }
        origin.made_by.extend(ins.step(&applied));
        let maker = description.maker.clone();
        let mut car = Car {
            id: id.clone(),
            description,
            spec,
            rows,
            tuning: None,
            engine_sound: cd
                .as_ref()
                .and_then(|c| c.sound_set)
                .and_then(|n| sounds.get(&n))
                .map(|id| SoundRef {
                    part: id.clone(),
                    file: 0,
                }),
            visual: drawing.visual,
            paint_lighting: drawing.paint_lighting,
            draw: None,
            facts: cd.as_ref().and_then(|c| c.facts.clone()),
            paint_swatches: None,
        };
        car.tuning = tune(&car);
        let mut c = Contents::new();
        let key = |kind: Kind| Key {
            id: id.clone(),
            kind: kind.tag(),
            sub: 0,
        };
        let b = encode_blocks(&car).map_err(|e| format!("{id}: car: {}", e.0))?;
        entry(&mut c, key(Kind::Car), Kind::Car, &b, threads)?;
        drop((car, b));
        let b = encode_blocks(&drawing.textures).map_err(|e| format!("{id}: textures: {}", e.0))?;
        entry(&mut c, key(Kind::TexSet), Kind::TexSet, &b, threads)?;
        drop(b);
        let b = encode_blocks(&origin).map_err(|e| format!("{id}: origin: {}", e.0))?;
        entry(&mut c, key(Kind::Origin), Kind::Origin, &b, threads)?;
        let path = format!("cars/{id}.ovf");
        let n = inst.put(&path, &c).map_err(|e| e.to_string())?;
        log(format!("W\tgt3\t{path}\t{}\t{n}", c.len()));
        match cd {
            Some(mut cd) => {
                cd.description.maker = maker;
                written.push(cd)
            }
            None => {
                log(format!("N\tgt3\t{id}\tno paramdb row: description and spec left empty"));
                written.push(data::CarData {
                    id,
                    from: ("", String::new()),
                    spec: CarSpec::default(),
                    description: Description {
                        maker,
                        ..Description::default()
                    },
                    facts: None,
                    names_from: Vec::new(),
                    sound_set: None,
                });
            }
        }
    }
    Ok(written)
}

/// A course's origin: made by this step, from its course file (by name), found on the disc.
pub fn course_origin(disc: &str, name: &str) -> Origin {
    Origin {
        made_by: vec![Step {
            tool: Tool {
                name: DATA_TOOL.into(),
                version: Some(DATA_VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: vec![Input {
            name: format!("courses/EU/{name}"),
            sha: None,
        }],
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.to_string(),
            code: name.to_string(),
        }],
    }
}

/// The course heads written with their facts, and the ids of the courses left out.
type CoursesWritten = (Vec<(Course, CourseFacts)>, Vec<String>);

/// Step 4, courses: each course whole (course head, texture set, physics, racing lines, origin, a cell per sub) in
/// `courses/<id>.ovf`, one at a time. A course whose data or drawing does not build is left out (logged `N`). The
/// heads written with their main ground ([`data::main_ground`]), for the catalog, and the ids left out.
fn courses(
    gt3: &Gt3Disc,
    disc: &str,
    (ins, line): (&Inserts, Liner<'_>),
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<CoursesWritten, String> {
    let mut written = Vec::new();
    let mut failed = Vec::new();
    let codes = parts::courses(gt3);
    let names = CourseNames::read(&Inflated(gt3));
    for note in &names.notes {
        log(format!("I\tgt3\tcourse names\t{note}"));
    }
    for n in &codes {
        let n = n.clone();
        let id = data::course_id(&n);
        let file = match parts::contents(gt3, &format!("courses/EU/{n}")) {
            Ok(f) => f,
            Err(e) => {
                log(format!("N\tgt3\t{id}\tcourse file: {}", e.0));
                failed.push(id);
                continue;
            }
        };
        let mut r = match course::course(&id, file) {
            Ok(r) => r,
            Err(e) => {
                log(format!("N\tgt3\t{id}\t{}", e.0));
                failed.push(id);
                continue;
            }
        };
        r.course.names = names.names(&n);
        for note in &r.notes {
            log(format!("I\tgt3\t{id}\t{note}"));
        }
        let mut c = Contents::new();
        let key = |kind: Kind, sub: u32| Key {
            id: id.clone(),
            kind: kind.tag(),
            sub,
        };
        let b = encode_blocks(&r.course).map_err(|e| format!("{id}: course: {}", e.0))?;
        entry(&mut c, key(Kind::Course, 0), Kind::Course, &b, threads)?;
        let b = encode_blocks(&r.tex).map_err(|e| format!("{id}: textures: {}", e.0))?;
        entry(&mut c, key(Kind::TexSet, 0), Kind::TexSet, &b, threads)?;
        let b = encode_blocks(&r.physics).map_err(|e| format!("{id}: physics: {}", e.0))?;
        entry(&mut c, key(Kind::Physics, 0), Kind::Physics, &b, threads)?;
        let mut origin = course_origin(disc, &n);
        match line(&r.physics) {
            Ok(l) => {
                let b = encode_blocks(&l).map_err(|e| format!("{id}: racing lines: {}", e.0))?;
                entry(&mut c, key(Kind::RaceLines, 0), Kind::RaceLines, &b, threads)?;
                origin.made_by.push(l.step());
            }
            Err(e) => log(format!("N\tgt3\t{id}\tno racing lines: {e}")),
        }
        origin
            .inputs
            .extend(names.sources(&n).into_iter().map(|name| Input { name, sha: None }));
        // the insertion file's entries, the course's last step (layout: the catalog line; note: the origin only)
        let applied: Vec<&Entry> = ins.of(&id).collect();
        for e in &applied {
            log(format!(
                "N\tgt3\t{id}\t{} = {} ({})",
                e.field.name(),
                e.value,
                ins.mark(e)
            ));
        }
        origin.made_by.extend(ins.step(&applied));
        let b = encode_blocks(&origin).map_err(|e| format!("{id}: origin: {}", e.0))?;
        entry(&mut c, key(Kind::Origin, 0), Kind::Origin, &b, threads)?;
        for cell in &r.cells {
            let b = encode_blocks(cell).map_err(|e| format!("{id}: cell {}: {}", cell.index, e.0))?;
            entry(&mut c, key(Kind::Cell, cell.index), Kind::Cell, &b, threads)?;
        }
        let path = format!("courses/{id}.ovf");
        let k = inst.put(&path, &c).map_err(|e| e.to_string())?;
        log(format!("W\tgt3\t{path}\t{}\t{k}", c.len()));
        let (mut head, _) = data::empty_course(&id);
        head.names = r.course.names.clone();
        head.length_m = r.course.length_m;
        let mut facts = CourseFacts::of(&r.physics, &n, &codes);
        facts.layout = ins.get(&id, Field::Layout).and_then(|e| ovol::insert::layout(&e.value));
        written.push((head, facts));
    }
    Ok((written, failed))
}

/// The catalog of the cars and courses written (`catalog/catalog.ovf`).
fn catalog(
    gt3: &Gt3Disc,
    cars: &[data::CarData],
    courses: &[(Course, CourseFacts)],
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<(), String> {
    let serial = parts::serial(gt3);
    let catalog = data::catalog(&serial, cars, courses);
    let b = encode_blocks(&catalog).map_err(|e| format!("catalog: {}", e.0))?;
    let mut c = Contents::new();
    entry(
        &mut c,
        Key {
            id: CATALOG_ID.into(),
            kind: Kind::Catalog.tag(),
            sub: 0,
        },
        Kind::Catalog,
        &b,
        threads,
    )?;
    let n = inst.put("catalog/catalog.ovf", &c).map_err(|e| e.to_string())?;
    log(format!(
        "W\tgt3\tcatalog/catalog.ovf\t{} cars, {} courses\t{n}",
        cars.len(),
        courses.len()
    ));
    Ok(())
}
