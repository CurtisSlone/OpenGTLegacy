//! GT4's content install, called by `ovol-install` when an image holds `GT4.VOL`, into the `gt4`
//! volume of an OVol folder:
//!
//! * step 2: the disc stored as disc parts ([`parts`](crate::parts): an `Origin` and its `Source` entries per part,
//!   source entry `k` = input `k`, one part in memory at a time);
//! * steps 3 and 4: every car whole, one at a time: its data records ([`data`](crate::data)) with its drawing
//!   ([`draw::car`](crate::draw::car): the visual and its `TexSet`), and its `Origin` (`cars/<id>.ovf`: `Car`,
//!   `TexSet`, `Origin`); then every course whole, one at a time ([`course`](crate::course): `courses/<id>.ovf`:
//!   `Course`, `Physics`, a `Cell` per sub, `TexSet`, `Origin`); then the events, licenses and awards
//!   ([`career`](crate::career): `career.ovf`); then the volume's `Catalog` with a line per car and
//!   course written. A car or course whose records cannot be built is left out (logged `S`); any course left out
//!   makes the install an error after the commit.
//!
//! The car and course files hold no `Source` entries: the disc files they were built from are the disc parts' (the
//! `Origin` names them).

use std::collections::BTreeMap;
use std::path::Path;

use ovol::compression::store_many;
use ovol::format::codec::{Codec, encode_blocks};
use ovol::format::{Error, sha256};
use ovol::insert::{Decided, Entry, Field, Inserts};
use title_disc::image::Image;
use title_disc::career::{Career, put as put_career};
use ovol::io::write::{Installer, Writer};
use ovol::models::container::entry::Stored;
use ovol::models::container::file::Contents;
use ovol::models::container::header::LEVEL_INSTALL;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::{LockNote, VolumeName};
use ovol::models::records::car::{Car, Description};
use ovol::models::records::catalog::{CATALOG_FILE, CATALOG_ID, CourseLine, Region, SourceFacts};
use ovol::models::records::course::{Ground, Physics};
use ovol::models::records::engine_sound;
use ovol::models::records::event;
use ovol::models::records::model::{Names, SoundRef};
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::race_lines::Liner;
use ovol::models::records::tuning::Tuning;

use crate::draw::car as draw_car;
use crate::vol::{Gt4Disc, VOLS};
use crate::{career, course, data, parts};

/// The tool that stores the disc parts, as each part's origin names it.
pub const TOOL: &str = "ovol-install gt4disc";
/// Its version: another version makes the parts stale.
pub const VERSION: u32 = 1;

/// Whether an image holds GT4 (its first-layer game volume).
pub fn is_gt4(img: &Image) -> bool {
    img.files.contains_key(VOLS[0])
}

fn stored(kind: Kind, d: &[u8], bytes: Vec<u8>) -> Stored {
    Stored {
        kind_version: kind.version(),
        bytes,
        unpacked: d.len() as u64,
        sha_unpacked: sha256(d),
    }
}

/// The engine sound sets (CARSOUND) as `EngineSound` records with their origins in `sound.ovf`; the sets written
/// and their records' IDs, for the cars.
fn sound_sets(
    gt4: &Gt4Disc,
    img: &Image,
    disc: &str,
    listing: &BTreeMap<String, Vec<(String, parts::Src)>>,
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<BTreeMap<u32, String>, Error> {
    let names: BTreeMap<String, Vec<String>> = listing
        .iter()
        .map(|(p, l)| (p.clone(), l.iter().map(|(n, _)| n.clone()).collect()))
        .collect();
    let src: BTreeMap<&str, &parts::Src> = listing.values().flatten().map(|(n, s)| (n.as_str(), s)).collect();
    let (sets, notes) = engine_sound::sets(
        &names,
        &|p| parts::part_id(disc, p),
        &|n| src.get(n).and_then(|s| parts::read(gt4, img, s).ok()),
        "gt4",
    );
    for n in notes {
        log(format!("N\tgt4\t{n}"));
    }
    let mut ids = BTreeMap::new();
    if sets.is_empty() {
        return Ok(ids);
    }
    let banks: usize = sets.iter().map(|(e, _)| e.banks.len()).sum();
    let mut encoded: Vec<(String, Kind, Vec<u8>)> = Vec::new();
    for (es, files) in &sets {
        let origin = Origin {
            made_by: vec![Step {
                tool: Tool {
                    name: data::TOOL.into(),
                    version: Some(data::VERSION),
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
        encoded.push((es.id.clone(), Kind::EngineSound, enc(es, &es.id)?));
        encoded.push((es.id.clone(), Kind::Origin, enc(&origin, &es.id)?));
        ids.insert(es.set, es.id.clone());
    }
    let datas: Vec<&[u8]> = encoded.iter().map(|e| e.2.as_slice()).collect();
    let path = engine_sound::FILE;
    let packed = store_many(&datas, LEVEL_INSTALL, threads).map_err(|e| Error(format!("{path}: {e}")))?;
    let mut c = Contents::new();
    for ((id, kind, d), bytes) in encoded.iter().zip(packed) {
        c.insert(
            Key {
                id: id.clone(),
                kind: kind.tag(),
                sub: 0,
            },
            stored(*kind, d, bytes),
        );
    }
    let n = inst.put(path, &c).map_err(|e| Error(format!("{path}: {e}")))?;
    log(format!("W\tgt4\t{path}\t{}\t{n}", c.len()));
    log(format!("I\tgt4\tengine sound\t{} sets, {banks} banks", sets.len()));
    Ok(ids)
}

/// Packs `entries` ((kind, sub, data)) under `id` and writes them as content file `path`; returns the file's size.
fn put(
    inst: &Installer,
    path: &str,
    id: &str,
    entries: &[(Kind, u32, &[u8])],
    threads: usize,
) -> Result<(usize, u64), Error> {
    let datas: Vec<&[u8]> = entries.iter().map(|e| e.2).collect();
    let packed = store_many(&datas, LEVEL_INSTALL, threads).map_err(|e| Error(format!("{path}: {e}")))?;
    let mut c = Contents::new();
    for ((kind, sub, d), bytes) in entries.iter().zip(packed) {
        c.insert(
            Key {
                id: id.into(),
                kind: kind.tag(),
                sub: *sub,
            },
            stored(*kind, d, bytes),
        );
    }
    let n = inst.put(path, &c).map_err(|e| Error(format!("{path}: {e}")))?;
    Ok((c.len(), n))
}

fn enc<T: Codec>(v: &T, what: &str) -> Result<Vec<u8>, Error> {
    encode_blocks(v).map_err(|e| Error(format!("{what}: {}", e.0)))
}

/// The step that makes the menu art record, as its origin names it.
pub const MENU_TOOL: &str = "ovol-install gt4menu";
/// Its version.
pub const MENU_VERSION: u32 = 1;

/// The menu art: `gt4-menu` (Ui2d and Origin) in `menu.ovf`. Art that does not build is left out (`S` line).
fn menu(gt4: &Gt4Disc, disc: &str, inst: &Installer, threads: usize, log: &mut dyn FnMut(String)) -> Result<(), Error> {
    let u = match crate::menuart::build(gt4) {
        Ok(u) => u,
        Err(e) => {
            log(format!("S\tgt4\tmenu art\t{}", e.0));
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
    let (d, o) = (enc(&u, &u.id)?, enc(&origin, &u.id)?);
    let path = ovol::models::records::ui2d::MENU_FILE;
    let (n, size) = put(
        inst,
        path,
        &u.id,
        &[(Kind::Ui2d, 0, &d), (Kind::Origin, 0, &o)],
        threads,
    )?;
    log(format!("W\tgt4\t{path}\t{n}\t{size}"));
    log(format!(
        "I\tgt4\tmenu art\t{} images\t{} pieces",
        u.images.len(),
        u.pieces.len()
    ));
    Ok(())
}

/// The events, licenses and awards ([`crate::career`]) in `career.ovf`. Tables that do not read keep the rest of the
/// install (`S` line).
fn career_file(
    gt4: &Gt4Disc,
    disc: &str,
    inst: &Installer,
    threads: usize,
    log: &mut dyn FnMut(String),
) -> Result<(), Error> {
    let (t, r) = match career::CareerTables::read(gt4).and_then(|t| career::career_records(&t).map(|r| (t, r))) {
        Ok(x) => x,
        Err(e) => {
            log(format!("S\tgt4\tevents and licenses\t{}", e.0));
            return Ok(());
        }
    };
    let events: BTreeMap<&str, &event::Event> = r.events.iter().map(|e| (e.id.as_str(), e)).collect();
    let origin = |id: &str| Origin {
        made_by: vec![Step {
            tool: Tool {
                name: data::TOOL.into(),
                version: Some(data::VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: career::inputs(&t, events.get(id).copied())
            .into_iter()
            .map(|name| Input { name, sha: None })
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
        awards: &r.awards,
    };
    let (n, size) = put_career(inst, all, &origin, threads).map_err(|e| Error(e.to_string()))?;
    log(format!("W\tgt4\t{}\t{n}\t{size}", event::FILE));
    log(format!(
        "I\tgt4\tcareer\t{} events\t{} licenses\t{} awards",
        r.events.len(),
        r.licenses.len(),
        r.awards.len()
    ));
    Ok(())
}

/// The SpecDB tables a car's drawing reads beyond its data records' (axles and paint names).
const DRAW_TABLES: [&str; 8] = [
    "DEFAULT_PARTS",
    "CHASSIS",
    "RACINGMODIFY",
    "FRONTTIRE",
    "REARTIRE",
    "TIRESIZE",
    "CAR_VARIATION_american",
    "VARIATIONamerican",
];

/// A whole car's origin: the data records' inputs, then its paint file (when the disc has one) after its car file,
/// and the SpecDB tables only the drawing reads (when the car has a row).
pub(crate) fn whole_origin(mut o: Origin, gt4: &Gt4Disc, specdb: &str, code: &str, has_row: bool) -> Origin {
    let lod = format!("{}{code}", data::CAR_LOD);
    let pat = format!("{lod}.pat");
    if gt4.members.contains_key(&pat) {
        let at = o.inputs.iter().position(|i| i.name == lod).map_or(0, |k| k + 1);
        o.inputs.insert(at, Input { name: pat, sha: None });
    }
    if has_row {
        for t in DRAW_TABLES {
            let name = format!("{specdb}{t}.dbt");
            if !o.inputs.iter().any(|i| i.name == name) {
                o.inputs.push(Input { name, sha: None });
            }
        }
    }
    o
}

/// A course's origin (made by `ovol-install gt4data` 1): its course file, then its `.ad` when the disc has one, by
/// name; found on `disc` under the course's name.
pub fn course_origin(gt4: &Gt4Disc, disc: &str, name: &str) -> Origin {
    Origin {
        made_by: vec![Step {
            tool: Tool {
                name: data::TOOL.into(),
                version: Some(data::VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: course::inputs(gt4, name)
            .into_iter()
            .map(|name| Input { name, sha: None })
            .collect(),
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.into(),
            code: name.into(),
        }],
    }
}

/// The ground covering the most road area, by the course's surface table (None: no table, or the code is not
/// proved).
pub fn main_ground(p: &Physics) -> Option<Ground> {
    let t = p.surfaces.as_ref()?;
    let mut area: std::collections::BTreeMap<u8, f64> = std::collections::BTreeMap::new();
    for (tri, code) in p.road_tris.iter().zip(&p.road_surface) {
        let v = |i: u32| p.road_points[i as usize].map(f64::from);
        let (a, b, c) = (v(tri[0]), v(tri[1]), v(tri[2]));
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

/// A course's catalog line: its names (the course head's, [`crate::names`]), length, main ground and the course it
/// runs in reverse (`codes`: every course file on the disc). The layout is None here: the insertion file gives it
/// (`assets/insert/gt4.yaml` `layouts`, from the runway's start and goal V and the HUD map's ribbon).
pub fn course_line(p: &Physics, names: &Names, name: &str, codes: &[String], disc: &str) -> CourseLine {
    CourseLine {
        id: p.id.clone(),
        names: names.clone(),
        length_m: Some(p.length_m),
        layout: None,
        surface: main_ground(p),
        reverse_of: crate::names::reverse_of(name, codes).map(|f| course::course_id(&f)),
        source: SourceFacts {
            edition_of: None,
            region: Region::of_serial(disc.split('#').next().unwrap_or(disc)),
        },
    }
}

/// GT4's insert facts (`assets/insert/gt4.yaml` in the `game` volume).
pub fn inserts(decided: &Decided) -> Result<Inserts, Error> {
    decided.inserts("gt4")
}

/// Applies car `id`'s insertion entries, the last step of its build: `maker` sets the description's maker; a
/// `data_from` was applied by the caller (the linked car's description, spec and rows); a `note` is kept in the
/// origin only. Every entry is marked in `origin` (an [`ovol::insert::TOOL`] step). A car with no SpecDB row and no
/// entry is logged.
fn apply_inserts(
    ins: &Inserts,
    d: &mut Description,
    origin: &mut Origin,
    id: &str,
    has_row: bool,
    log: &mut dyn FnMut(String),
) {
    let applied: Vec<&Entry> = ins.of(id).collect();
    for e in &applied {
        // checked before anything is written (`run`): no other field reaches a car
        if e.field == Field::Maker {
            d.maker = Some(e.value.clone());
        }
        log(format!(
            "N\tgt4\t{id}\t{} = {} ({})",
            e.field.name(),
            e.value,
            ins.mark(e)
        ));
    }
    if applied.is_empty() && !has_row {
        log(format!(
            "N\tgt4\t{id}\tno SpecDB row and no entry in {}: left blank",
            ins.file
        ));
    }
    origin.made_by.extend(ins.step(&applied));
}

/// What gives a car its `tuning` (the generated part options), from the car record with
/// its description, spec and rows final; None leaves the field empty. The installer passes GT2's measured rule
/// when it finds a GT2 install.
pub type Tuner<'a> = &'a dyn Fn(&Car) -> Option<Tuning>;

/// Installs GT4 from `img` into OVol folder `root`; `log` gets one line per file written (`W gt4 <path> <entries>
/// <bytes>`) and one per car or course left out (`S gt4 <code> <why>`). `decided` is what the installers take from the
/// `game` volume (the makers, GT4's insert facts).
pub fn run(
    img: &Image,
    root: &Path,
    threads: usize,
    (tune, line, decided): (Tuner<'_>, Liner<'_>, &Decided),
    log: &mut dyn FnMut(String),
) -> Result<(), Error> {
    let gt4 = Gt4Disc::open(img)?;
    let disc = parts::identity(&gt4)?;
    log(format!("I\tgt4\t{disc}\t{} members", gt4.members.len()));
    let listing = parts::listing(&gt4, img)?;
    let sdb = data::Specdb::open(&gt4)?;
    let mut ins = inserts(decided)?;
    let makers = data::MakerIds::of(decided);
    let inst = Installer::begin(
        root,
        VolumeName::Gt4,
        Writer::Install,
        &LockNote {
            whole: true,
            ids: Vec::new(),
        },
    )
    .map_err(|e| Error(e.to_string()))?;

    // Step 2: the disc parts.
    for (part, list) in &listing {
        let id = parts::part_id(&disc, part);
        let files = parts::part_files(&gt4, img, list).map_err(|e| Error(format!("{part}: {}", e.0)))?;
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
                .map(|(n, _)| Input {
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
        let o = enc(&origin, part)?;
        let mut entries: Vec<(Kind, u32, &[u8])> = vec![(Kind::Origin, 0, &o)];
        for (k, (_, b)) in files.iter().enumerate() {
            let sub = u32::try_from(k).map_err(|_| Error(format!("{part}: too many files")))?;
            entries.push((Kind::Source, sub, b));
        }
        let path = format!("discs/{id}.ovf");
        let (n, size) = put(&inst, &path, &id, &entries, threads)?;
        log(format!("W\tgt4\t{path}\t{n}\t{size}"));
    }

    menu(&gt4, &disc, &inst, threads, log)?;
    let sounds = sound_sets(&gt4, img, &disc, &listing, &inst, threads, log)?;

    // Steps 3 and 4: each car whole (the catalog keeps its data, not its drawing). A car file the insertion file
    // gives a `data_from` waits until that car is built, then is drawn again on its axles and presented with its
    // description, spec and rows. The insertion file is applied last on every car (`apply_inserts`).
    let codes = data::car_codes(&gt4);
    let code_of: BTreeMap<String, String> = codes.iter().map(|c| (data::car_id(c), c.clone())).collect();
    let course_ids: Vec<String> = course::names(&gt4).iter().map(|n| course::course_id(n)).collect();
    ins.only(&Field::ITEM)?;
    for g in ins.keep_known(|id| code_of.contains_key(id) || course_ids.iter().any(|c| c == id)) {
        log(format!("N\tgt4\t{g}"));
    }
    let misplaced: Vec<String> = ins
        .entries
        .iter()
        .filter(|e| match e.field {
            Field::Layout => !course_ids.contains(&e.id),
            Field::Maker | Field::DataFrom => !code_of.contains_key(&e.id),
            _ => false,
        })
        .map(|e| format!("{}: {} is not a field of {}", ins.mark(e), e.field.name(), e.id))
        .collect();
    if !misplaced.is_empty() {
        return Err(Error(misplaced.join("; ")));
    }
    let mut cars = Vec::new();
    let mut linked: Vec<(String, [[f64; 3]; 2])> = Vec::new();
    // car files with no SpecDB row: (code, level 0 box), for the same-body check
    let mut nameless: Vec<(String, Option<[[f64; 3]; 2]>)> = Vec::new();
    let mut deferred: Vec<String> = Vec::new();
    let write_car = |mut b: data::BuiltCar,
                     drawing: draw_car::CarDrawing,
                     stand_in: Option<(&str, &data::BuiltCar)>,
                     cars: &mut Vec<_>,
                     log: &mut dyn FnMut(String)|
     -> Result<(), Error> {
        let mut origin = whole_origin(b.origin, &gt4, &sdb.dir, &b.code, b.row.is_some() || stand_in.is_some());
        if let Some((_, s)) = stand_in {
            b.car.description = s.car.description.clone();
            b.car.spec = s.car.spec.clone();
            b.car.rows = s.car.rows.clone();
            b.car.facts = s.car.facts.clone();
            for i in &s.origin.inputs {
                if i.name.starts_with(&sdb.dir) && !origin.inputs.iter().any(|x| x.name == i.name) {
                    origin.inputs.push(i.clone());
                }
            }
        }
        apply_inserts(
            &ins,
            &mut b.car.description,
            &mut origin,
            &b.car.id,
            b.row.is_some(),
            log,
        );
        let set = data::sound_set(stand_in.map_or(&b.title, |(_, s)| &s.title));
        b.car.engine_sound = set.and_then(|n| sounds.get(&n)).map(|id| SoundRef {
            part: id.clone(),
            file: 0,
        });
        b.car.tuning = tune(&b.car);
        b.car.visual = drawing.visual;
        b.car.draw = Some(drawing.draw);
        b.car.paint_lighting = drawing.paint_lighting;
        let id = b.car.id.clone();
        let (c, t, o) = (enc(&b.car, &id)?, enc(&drawing.textures, &id)?, enc(&origin, &id)?);
        let path = format!("cars/{id}.ovf");
        let (n, size) = put(
            &inst,
            &path,
            &id,
            &[(Kind::Car, 0, &c), (Kind::TexSet, 0, &t), (Kind::Origin, 0, &o)],
            threads,
        )?;
        log(format!("W\tgt4\t{path}\t{n}\t{size}"));
        b.car.visual = data::no_visual();
        b.car.draw = None;
        b.car.paint_lighting = None;
        cars.push(b.car);
        Ok(())
    };
    let mut kept: BTreeMap<String, data::BuiltCar> = BTreeMap::new();
    for code in &codes {
        let b = data::car(&sdb, &disc, code, &makers)?;
        let from = ins.get(&b.car.id, Field::DataFrom);
        if let (Some(e), Some(_)) = (from, b.row) {
            return Err(Error(format!(
                "{}: {} has a SpecDB row: data_from is for car files with none",
                ins.mark(e),
                b.car.id
            )));
        }
        let drawing = match draw_car::from_disc(&gt4, &sdb, code) {
            Ok(d) => d,
            Err(e) => {
                log(format!("S\tgt4\t{code}\t{}", e.0));
                continue;
            }
        };
        let body = data::lod0_box(&drawing.visual);
        if b.row.is_none() {
            nameless.push((code.clone(), body));
            if from.is_some() {
                deferred.push(code.clone());
                continue;
            }
        } else if let Some(bx) = body {
            linked.push((code.clone(), bx));
            kept.insert(
                code.clone(),
                data::BuiltCar {
                    code: b.code.clone(),
                    row: b.row,
                    car: b.car.clone(),
                    origin: b.origin.clone(),
                    title: BTreeMap::new(),
                },
            );
        }
        write_car(b, drawing, None, &mut cars, log)?;
    }
    for code in &deferred {
        let b = data::car(&sdb, &disc, code, &makers)?;
        let e = ins
            .get(&b.car.id, Field::DataFrom)
            .ok_or_else(|| Error(format!("{code}: data_from gone")))?;
        let from = code_of
            .get(&e.value)
            .ok_or_else(|| Error(format!("{}: no car {}", ins.mark(e), e.value)))?;
        let s = kept.get(from).ok_or_else(|| {
            Error(format!(
                "{}: {} has no SpecDB row or no drawn body to give",
                ins.mark(e),
                e.value
            ))
        })?;
        // the wheels on the linked car's axles (its paint names stay the file's own: none)
        let mut rows = sdb.draw_rows(code);
        let linked_rows = sdb.draw_rows(from);
        rows.axles = linked_rows.axles;
        rows.ride = linked_rows.ride;
        let drawing = match draw_car::from_disc_with(&gt4, code, &rows) {
            Ok(d) => d,
            Err(err) => {
                log(format!("S\tgt4\t{code}\t{}", err.0));
                continue;
            }
        };
        write_car(b, drawing, Some((from, s)), &mut cars, log)?;
    }
    // the same-body rule against the file's links (the file is applied; a difference is logged)
    let (mut agree, mut differ) = (0, 0);
    for (code, bx) in &nameless {
        let rule = bx.as_ref().and_then(|bx| data::same_body(code, bx, &linked));
        let file = ins
            .get(&data::car_id(code), Field::DataFrom)
            .and_then(|e| code_of.get(&e.value))
            .map(String::as_str);
        if rule == file {
            agree += usize::from(file.is_some());
        } else {
            differ += 1;
            log(format!(
                "N\tgt4\t{code}\tinsert check: the same-body rule finds {}, {} says {}",
                rule.unwrap_or("none"),
                ins.file,
                file.unwrap_or("none")
            ));
        }
    }
    let blank = nameless.len() - deferred.len();
    log(format!(
        "I\tgt4\tcars\t{} written\t{} with no SpecDB row\t{} data from the same-body car\t{blank} left blank\t\
         same-body rule: {agree} agree, {differ} differ",
        cars.len(),
        nameless.len(),
        deferred.len()
    ));
    // Step 4: each course whole (its records built in memory, then written; one course at a time).
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    let codes = course::names(&gt4);
    let names = crate::names::CourseNames::read(&gt4);
    for note in &names.notes {
        log(format!("I\tgt4\tcourse names\t{note}"));
    }
    for name in &codes {
        let mut b = match course::from_disc(&gt4, name) {
            Ok(b) => b,
            Err(e) => {
                log(format!("S\tgt4\t{name}\t{}", e.0));
                failed.push(name.clone());
                continue;
            }
        };
        let id = b.physics.id.clone();
        // the snow courses (SNOWFX): GT4's own course type, SpecDB `COURSE` +0x10 = 3
        b.physics.snow = sdb.is_snow(name);
        if b.physics.snow {
            log(format!("I\tgt4\t{id}\tsnow course (COURSE +0x10 = 3)"));
        }
        b.course.names = names.names(name);
        for note in &b.notes {
            log(format!("I\tgt4\t{id}\t{note}"));
        }
        let mut origin = course_origin(&gt4, &disc, name);
        origin
            .inputs
            .extend(names.sources(name).into_iter().map(|name| Input { name, sha: None }));
        // the insertion file's entries, the course's last step (layout: the catalog line; note: the origin only)
        let applied: Vec<&Entry> = ins.of(&id).collect();
        let layout = applied
            .iter()
            .find(|e| e.field == Field::Layout)
            .and_then(|e| ovol::insert::layout(&e.value));
        for e in &applied {
            log(format!(
                "N\tgt4\t{id}\t{} = {} ({})",
                e.field.name(),
                e.value,
                ins.mark(e)
            ));
        }
        origin.made_by.extend(ins.step(&applied));
        let mut recs = vec![
            (Kind::Course, 0, enc(&b.course, &id)?),
            (Kind::Physics, 0, enc(&b.physics, &id)?),
        ];
        match line(&b.physics) {
            Ok(l) => {
                recs.push((Kind::RaceLines, 0, enc(&l, &id)?));
                origin.made_by.push(l.step());
            }
            Err(e) => log(format!("N\tgt4\t{id}\tno racing lines: {e}")),
        }
        for c in &b.cells {
            recs.push((Kind::Cell, c.index, enc(c, &id)?));
        }
        recs.push((Kind::TexSet, 0, enc(&b.textures, &id)?));
        recs.push((Kind::Origin, 0, enc(&origin, &id)?));
        let entries: Vec<(Kind, u32, &[u8])> = recs.iter().map(|(k, s, d)| (*k, *s, d.as_slice())).collect();
        let path = format!("courses/{id}.ovf");
        let (n, size) = put(&inst, &path, &id, &entries, threads)?;
        log(format!("W\tgt4\t{path}\t{n}\t{size}"));
        let mut line = course_line(&b.physics, &b.course.names, name, &codes, &disc);
        line.layout = layout;
        lines.push(line);
    }
    career_file(&gt4, &disc, &inst, threads, log)?;
    let mut cat = data::catalog(&cars.iter().collect::<Vec<_>>(), &disc);
    lines.sort_by(|a, b| a.id.cmp(&b.id));
    cat.courses = lines;
    let d = enc(&cat, "catalog")?;
    let (n, size) = put(&inst, CATALOG_FILE, CATALOG_ID, &[(Kind::Catalog, 0, &d)], threads)?;
    log(format!("W\tgt4\t{CATALOG_FILE}\t{n}\t{size}"));
    inst.commit().map_err(|e| Error(e.to_string()))?;
    // an install that lost any course does not end as a success (the volume holds the rest, for the log)
    if !failed.is_empty() {
        return Err(Error(format!(
            "gt4: {} course(s) failed to install (logged S): {}",
            failed.len(),
            failed.join(", ")
        )));
    }
    Ok(())
}
