//! A mod folder as the source of a mod: a player's changed copy of installed cars, where a disc
//! mod is another disc's cars. Three commands, as the game's Mods rows use them:
//!
//! ```text
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 export <content id> to <mod folder> [name <text>]
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 check <mod folder>
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 add <mod folder>
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 pack <mod folder>
//! ```
//!
//! `export` writes an installed car into the folder as files a player can edit. `check` reads the folder against
//! the install and writes `check.txt` (the problems, or "No problems."); nothing else is written. `add` checks,
//! then installs each changed car as `<base id>~<tag>` the way a disc mod's cars are ([`crate::edition`]): the
//! game's own files are only read.
//!
//! **What is the mod's own in the install** (so that add, add again and remove touch nothing of the game's): every
//! item's origin names one disc, the install's serial with a hash of the tag that no disc gets (`folder_disc`), under which
//! no disc part is stored; a car nobody changed is not handed on.
//!
//! `pack` writes a checked folder's changes as one mod file, `<tag>.gtmod`, beside the folder: the file to hand to
//! another player. It holds what the player changed and nothing of the game ([`modfile::pack`]); `check` and `add`
//! take it where they take a folder, and put the changes on the installed game's own car.
//!
//! Tracks, and a car's model, are not read from a folder yet.

use std::collections::BTreeMap;
use std::path::Path;

use modfile::edit::{Applied, CarBase, Edit, apply_car};
use modfile::track::{TrackBase, apply_track};
use modfile::manifest::{self, ItemKind, Manifest};
use modfile::pack::{self, Pack};
use modfile::{Faults, folder as files, texture};
use ovol::format::codec::encode_blocks;
use ovol::format::{Error, sha256};
use title_disc::addon::{Adder, CarIn, CourseIn, CourseRecords, Installed, Which, With};
use title_disc::edition::{self as ed, Edition, Item, Outcome, sound_hash};
use ovol::insert::Decided;
use ovol::io::read::Volume;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::VolumeName;
use ovol::models::records::Record;
use ovol::models::records::car::Car;
use ovol::models::records::gt2_classic::{CARS_ID, Gt2Classic};
use ovol::models::records::gt2_rows::CarRows;
use ovol::models::records::origin::{Found, Origin, Step};
use ovol::models::records::texture::{Pixels, TexSet};

use crate::edition::{self, How, Source};

/// The setting of an item's installer step that says it came from a folder: a hash of what the player changed.
pub const SETTING_EDIT: &str = "edit";

fn game(volume: VolumeName) -> &'static str {
    volume.dir()
}

fn open(root: &Path, volume: VolumeName) -> Result<Volume, String> {
    let dir = root.join(volume.dir());
    let name = manifest::game_name(game(volume));
    if !dir.is_dir() {
        return Err(format!("{name} is not installed. Install {name} first."));
    }
    Volume::open(&dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// GT2's 5-character car code as its number (6 bits a character).
fn car_code(s: &str) -> Option<u32> {
    ovol::models::records::codes::pack_code(s)
}

/// GT2's car rows record (None: another title, or an install without one).
fn classic(vol: &Volume, volume: VolumeName) -> Option<Gt2Classic> {
    (volume == VolumeName::Gt2).then(|| ed::record::<Gt2Classic>(vol, CARS_ID, Kind::Gt2Classic).ok()).flatten()
}

fn row_of(db: &CarRows, id: &str) -> Option<usize> {
    let code = car_code(id.strip_prefix("gt2-")?)?;
    db.cars.iter().position(|c| c.id == code)
}

/// Sets on a GT2 `car` every figure its rows give that is another one in `now` than in `stock` (the rows as an
/// install fills a car's spec and description from them): the catalog line and the menus read the car, the game
/// drives on the rows.
fn follow_rows(car: &mut Car, stock: &CarRows, now: &CarRows) -> Result<(), String> {
    use ovol::models::records::paths::Paths;
    let Some(code) = car.id.strip_prefix("gt2-").map(|c| c.split(ed::MARK).next().unwrap_or(c).to_string()) else { return Ok(()) };
    let leaves = |rows: &CarRows| -> Result<Option<Vec<_>>, String> {
        let db = title_gt2::rows::database_of(rows).map_err(|e| e.0)?;
        Ok(title_gt2::rows::figures(&db, &code).map_err(|e| e.0)?.map(|(spec, description)| {
            let mut v = Vec::new();
            spec.leaves("spec", &mut v);
            description.leaves("description", &mut v);
            v
        }))
    };
    let (Some(old), Some(new)) = (leaves(stock)?, leaves(now)?) else { return Ok(()) };
    let old: BTreeMap<_, _> = old.into_iter().collect();
    for (path, v) in new {
        if old.get(&path) != Some(&v) {
            modfile::text::set(car, &path, &v).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    Ok(())
}

/// How a title stores a true-color picture a player repainted.
fn encode(volume: VolumeName) -> fn(u32, u32, &[u8]) -> Pixels {
    match volume {
        VolumeName::Gt3 | VolumeName::Gt4 => |w, h, rgba| title_gt4::draw::bc::pixels(w, h, rgba, false),
        _ => texture::plain,
    }
}

/// An installed car as a mod's base.
struct Base {
    car: Car,
    textures: TexSet,
    origin: Origin,
}

fn base(vol: &Volume, id: &str) -> Result<Base, Error> {
    Ok(Base {
        car: ed::record(vol, id, Kind::Car)?,
        textures: ed::record(vol, id, Kind::TexSet)?,
        origin: ed::record(vol, id, Kind::Origin)?,
    })
}

/// A car's name for a line: its US English name, else its first, else its ID.
fn name_of(car: &Car) -> String {
    let n = &car.description.names;
    let us = n.iter().find(|(l, _)| l == "en-US").or_else(|| n.first());
    us.map(|(_, n)| n.clone()).unwrap_or_else(|| car.id.clone())
}

/// A track's name for a mod: its US English one, else its first, else its ID.
fn track_name(c: &ovol::models::records::course::Course) -> String {
    let en = c.names.iter().find(|n| n.0 == "en-US").or(c.names.first());
    en.map_or_else(|| c.id.clone(), |n| n.1.clone())
}

/// A mod's name from a car's or a given one: short ([`manifest::MAX_NAME`] bytes), cut at a letter.
fn label_of(name: &str) -> String {
    let mut label = String::new();
    for c in name.chars().filter(|c| !c.is_control()) {
        if label.len() + c.len_utf8() > manifest::MAX_NAME {
            break;
        }
        label.push(c);
    }
    label.trim().to_string()
}

/// Writes installed car `id` of the install under `root` into the mod folder `folder` (a new mod named `name`, or
/// the car's name; or one more car of the mod that is there). The line to show.
pub fn export(root: &Path, volume: VolumeName, id: &str, folder: &Path, name: Option<&str>) -> Result<String, String> {
    if ed::tag_of(id).is_some() {
        return Err("It belongs to a mod. Cars and tracks of mods cannot be exported yet.".into());
    }
    let vol = open(root, volume)?;
    let n = match base(&vol, id) {
        Ok(b) => {
            let classic = classic(&vol, volume);
            let rows = classic.as_ref().and_then(|c| c.cars.as_ref()).and_then(|db| Some((db, row_of(db, id)?)));
            let car_base = CarBase { car: &b.car, textures: &b.textures, rows };
            let own = name_of(&b.car);
            let label = label_of(name.unwrap_or(&own));
            // (the tag of a new mod holds the folder's own mark: two players' mods of one car are two tags)
            files::write_car_as(folder, (&label, None), game(volume), env!("CARGO_PKG_VERSION"), &car_base)?
        }
        Err(_) => {
            let none = || format!("{id} is not an installed car or track of {}.", manifest::game_name(game(volume)));
            let recs = vol.find(&ed::key(id, Kind::Course)).and_then(|_| CourseRecords::read(&vol, id).ok()).ok_or_else(none)?;
            let own = track_name(&recs.course);
            let label = label_of(name.unwrap_or(&own));
            let track = TrackBase { course: &recs.course, textures: &recs.textures, cells: &recs.cells };
            files::write_track(folder, &label, game(volume), env!("CARGO_PKG_VERSION"), &track)?
        }
    };
    let shown = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    println!("I\t{}\texport {id}\t{n} files\t{}", volume.dir(), folder.display());
    Ok(format!("Exported to MODS/{shown}."))
}

/// A mod folder read against the install.
struct Examined {
    m: Manifest,
    /// The changed cars: the base, what changed, the records it gives.
    cars: Vec<(Base, Edit, Applied)>,
    /// The changed tracks: each one's records with the changes on them, and its base's origin.
    tracks: Vec<(CourseRecords, Origin)>,
    /// GT2: the car rows with every car's changes.
    rows: Option<CarRows>,
    /// How many items the mod lists.
    items: usize,
}

/// Decoding what was just encoded runs the record's own read checks.
fn reads<T: Record>(v: &T, what: &str) -> Result<(), String> {
    let d = encode_blocks(v).map_err(|e| format!("{what}: {}", e.0))?;
    T::decode_version(T::KIND.version(), &d).map(drop).map_err(|e| format!("{what}: {e}"))
}

/// Whether `path` is a mod file (`.gtmod`), where a mod folder is a folder.
pub fn is_pack(path: &Path) -> bool {
    pack::is_pack(path) && !path.is_dir()
}

/// The `mod.txt` of the mod folder or mod file at `path`, and the mod file as read.
fn source(path: &Path) -> (Manifest, Faults, Option<Pack>) {
    if is_pack(path) {
        let (p, f) = pack::open(path);
        (p.manifest.clone(), f, Some(p))
    } else {
        let (m, f) = files::manifest(path);
        (m, f, None)
    }
}

/// The `mod.txt` alone of the mod folder or mod file at `path`.
fn manifest_of(path: &Path) -> (Manifest, Faults) {
    if is_pack(path) { pack::manifest(path) } else { files::manifest(path) }
}

/// Writes the check of the mod at `path`: `check.txt` in a folder, `<name>.check.txt` beside a mod file.
fn write_check(path: &Path, faults: &Faults) -> Result<(), String> {
    if is_pack(path) {
        let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        files::write(dir, &pack::check_name(path), faults.check_txt().as_bytes())
    } else {
        files::write_check(path, faults)
    }
}

/// The line a row shows after the check of the mod at `path`.
fn check_line(path: &Path, faults: &Faults) -> String {
    match (is_pack(path), faults.errors()) {
        (false, _) => files::check_line(path, faults),
        (true, 0) => "No problems.".to_string(),
        (true, 1) => format!("1 problem. See MODS/{}.", pack::check_name(path)),
        (true, n) => format!("{n} problems. See MODS/{}.", pack::check_name(path)),
    }
}

fn examine(vol: &Volume, volume: VolumeName, folder: &Path, faults: &mut Faults) -> Examined {
    let (m, f, packed) = source(folder);
    faults.0.extend(f.0);
    let mut out = Examined { items: m.items.len(), m, cars: Vec::new(), tracks: Vec::new(), rows: None };
    if faults.stops() {
        return out;
    }
    let m = &out.m;
    if m.game != game(volume) {
        faults.error(
            manifest::FILE,
            format!("this mod is for {}, not for {}.", manifest::game_name(&m.game), manifest::game_name(game(volume))),
        );
        return out;
    }
    let classic = classic(vol, volume);
    let stock_rows = classic.as_ref().and_then(|c| c.cars.as_ref());
    let mut rows = stock_rows.cloned();
    let enc = encode(volume);
    let mut resized = 0u64;
    for (kind, id) in &m.items {
        if *kind == ItemKind::Track {
            match track(vol, (folder, m, packed.as_ref()), id, &enc, &mut resized, faults) {
                Ok(Some(t)) => out.tracks.push(t),
                Ok(None) => {}
                Err(why) => {
                    faults.error(manifest::FILE, why);
                    break;
                }
            }
            continue;
        }
        let Ok(b) = base(vol, id) else {
            faults.error(
                manifest::FILE,
                format!("{id} is not installed. Install {} first.", manifest::game_name(game(volume))),
            );
            continue;
        };
        let row = stock_rows.and_then(|db| Some((db, row_of(db, id)?)));
        let car_base = CarBase { car: &b.car, textures: &b.textures, rows: row };
        let before = faults.errors();
        let mut edit = match &packed {
            Some(p) => pack::read_car(p, &car_base, &enc, faults),
            None => files::read_car(folder, m, &car_base, &enc, faults),
        };
        if faults.errors() > before || edit.is_empty() {
            continue;
        }
        // (each car's resized pictures have a limit; so have all the mod's cars together)
        if let Err(why) = add_resized(&mut resized, &edit.textures, modfile::edit::MAX_RESIZED) {
            faults.error(manifest::FILE, why);
            break;
        }
        // On the rows as the mod's earlier cars left them: a row two cars share is copied for each.
        let onto = CarBase { rows: rows.as_ref().zip(row.map(|r| r.1)), ..car_base };
        let at = format!("{}/", kind.folder(id));
        match apply_car(&onto, &edit, &enc) {
            Ok(mut done) => {
                if let Some(r) = done.rows.take() {
                    rows = Some(r);
                }
                // (the decoded pictures are in the records now: kept here too, a mod of many cars takes GBs)
                edit.textures = Vec::new();
                let read = reads(&done.car, "the car").and_then(|()| reads(&done.textures, "its pictures"));
                match read {
                    Ok(()) => out.cars.push((b, edit, done)),
                    Err(why) => faults.error(&at, format!("the changes give a car the game cannot read ({why}). Undo the last change.")),
                }
            }
            Err(why) => faults.error(&at, format!("the changes cannot be used ({why}).")),
        }
    }
    if out.cars.iter().any(|c| !c.1.rows.is_empty()) {
        // (what a menu shows of the car follows its rows)
        if let (Some(stock), Some(now)) = (stock_rows, &rows) {
            for (b, _, done) in out.cars.iter_mut().filter(|c| !c.1.rows.is_empty()) {
                if let Err(why) = follow_rows(&mut done.car, stock, now) {
                    faults.error(&format!("cars/{}/", b.car.id), format!("the changed rows give no car figures ({why})."));
                }
            }
        }
        out.rows = rows;
    }
    if !faults.stops() && out.cars.is_empty() && out.tracks.is_empty() {
        faults.error(manifest::FILE, modfile::folder::NOTHING_CHANGED);
    }
    out
}

/// What the mod (a folder, or the mod file `packed`) changes on installed track `id`: its records with the changes
/// on them. None: nothing was changed, or it has a fault (in `faults`). Err: the whole mod is refused.
fn track(
    vol: &Volume,
    (folder, m, packed): (&Path, &Manifest, Option<&Pack>),
    id: &str,
    enc: &fn(u32, u32, &[u8]) -> Pixels,
    resized: &mut u64,
    faults: &mut Faults,
) -> Result<Option<(CourseRecords, Origin)>, String> {
    let read = vol.find(&ed::key(id, Kind::Course)).map(|_| (CourseRecords::read(vol, id), ed::record::<Origin>(vol, id, Kind::Origin)));
    let Some((Ok(mut recs), Ok(origin))) = read else {
        faults.error(manifest::FILE, format!("{id} is not installed. Install {} first.", manifest::game_name(&m.game)));
        return Ok(None);
    };
    let base = TrackBase { course: &recs.course, textures: &recs.textures, cells: &recs.cells };
    let before = faults.errors();
    let edit = match packed {
        Some(p) => pack::read_track(p, &base, enc, faults),
        None => files::read_track(folder, m, &base, enc, faults),
    };
    if faults.errors() > before || edit.is_empty() {
        return Ok(None);
    }
    add_resized(resized, &edit.textures, modfile::edit::MAX_RESIZED)?;
    let at = format!("{}/", ItemKind::Track.folder(id));
    let done = match apply_track(&base, &edit, enc) {
        Ok(done) => done,
        Err(why) => {
            faults.error(&at, format!("the changes cannot be used ({why})."));
            return Ok(None);
        }
    };
    if let Err(why) = reads(&done.course, "the track").and_then(|()| reads(&done.textures, "its pictures")) {
        faults.error(&at, format!("the changes give a track the game cannot read ({why}). Undo the last change."));
        return Ok(None);
    }
    (recs.course, recs.textures) = (done.course, done.textures);
    Ok(Some((recs, origin)))
}

/// Adds the bytes of the resized pictures among `ops` (4 a texel) to `total`: over `max` for the whole mod is
/// refused.
fn add_resized(total: &mut u64, ops: &[modfile::texture::TexOp], max: u64) -> Result<(), String> {
    for op in ops {
        if let modfile::texture::TexOp::Resized(r) = op {
            *total = total.saturating_add(u64::from(r.picture.width) * u64::from(r.picture.height) * 4);
        }
    }
    match *total > max {
        true => Err(format!("the mod's resized pictures are over {} MB together. Make them smaller.", max >> 20)),
        false => Ok(()),
    }
}

/// Checks the mod folder against the install under `root` and writes `check.txt`. The line to show, and whether
/// it can be installed.
pub fn check(root: &Path, volume: VolumeName, folder: &Path) -> Result<(String, bool), String> {
    let vol = open(root, volume)?;
    let mut faults = Faults::default();
    let x = examine(&vol, volume, folder, &mut faults);
    let _ = tag_ready(&vol, volume, (&x.m, is_pack(folder)), &mut faults);
    write_check(folder, &faults)?;
    for f in &faults.0 {
        println!("C\t{}\t{:?}\t{f}", volume.dir(), f.level);
    }
    println!("I\t{}\tcheck\t{} items, {} changed, {} problems", volume.dir(), x.items, x.cars.len() + x.tracks.len(), faults.errors());
    Ok((check_line(folder, &faults), !faults.stops()))
}

/// Writes the changes of the checked mod folder `folder` as the mod file `<tag>.gtmod` beside it. The line to
/// show.
pub fn share(root: &Path, volume: VolumeName, folder: &Path) -> Result<String, String> {
    if is_pack(folder) {
        return Err("This is a mod file already.".into());
    }
    let vol = open(root, volume)?;
    let mut faults = Faults::default();
    let x = examine(&vol, volume, folder, &mut faults);
    files::write_check(folder, &faults)?;
    if faults.stops() {
        return Err(files::check_line(folder, &faults));
    }
    let classic = classic(&vol, volume);
    let stock_rows = classic.as_ref().and_then(|c| c.cars.as_ref());
    let enc = encode(volume);
    let mut cars = Vec::new();
    // (pictures that go into the file nearly whole: a tinted true-color picture, a picture painted over)
    let mut whole: Vec<String> = Vec::new();
    for (b, _, _) in &x.cars {
        let rows = stock_rows.and_then(|db| Some((db, row_of(db, &b.car.id)?)));
        let car_base = CarBase { car: &b.car, textures: &b.textures, rows };
        let mut f = Faults::default();
        let Some(read) = files::car_files(folder, &x.m, &car_base, &mut f) else {
            return Err(f.0.first().map_or("The folder cannot be read.".to_string(), ToString::to_string));
        };
        let (members, held) = pack::car_members(&car_base, &read, &enc)?;
        whole.extend(held.into_iter().map(|f| format!("cars/{}/{f}", b.car.id)));
        cars.push((ItemKind::Car, b.car.id.clone(), members));
    }
    // (a track's members are made against the installed track, read again: the examined one has the changes on it)
    for (kind, id) in x.m.items.iter().filter(|i| i.0 == ItemKind::Track) {
        let Ok(recs) = CourseRecords::read(&vol, id) else { continue };
        let base = TrackBase { course: &recs.course, textures: &recs.textures, cells: &recs.cells };
        let mut f = Faults::default();
        let Some(read) = files::track_files(folder, &x.m, &base, &mut f) else {
            return Err(f.0.first().map_or("The folder cannot be read.".to_string(), ToString::to_string));
        };
        let (members, held) = pack::track_members(&base, &read, &enc)?;
        whole.extend(held.into_iter().map(|f| format!("tracks/{id}/{f}")));
        cars.push((*kind, id.clone(), members));
    }
    let bytes = pack::write_items(&x.m, &cars)?;
    let dir = folder.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = format!("{}.{}", x.m.tag, pack::EXT);
    // (a file of that name that is not this folder's earlier one is another mod's, and stays)
    if std::fs::symlink_metadata(dir.join(&name)).is_ok() {
        let (there, f) = pack::open(&dir.join(&name));
        if f.stops() || there.manifest.folder_id != x.m.folder_id {
            return Err(format!("MODS/{name} is another mod's file. Rename it, or change the tag line in mod.txt."));
        }
    }
    files::write(dir, &name, &bytes)?;
    println!("I\t{}\tpack\t{} items\t{} bytes\t{}", volume.dir(), cars.len(), bytes.len(), dir.join(&name).display());
    Ok(format!("Wrote MODS/{name}.{}", whole_line(&whole)))
}

/// The warning for a mod that is installed again with changes (a mod of cars, of tracks or of both).
fn replaces_line(label: &str) -> String {
    format!("this replaces the installed {label}. Recordings and best laps made with the earlier version were on that version.")
}

/// What Share adds to its line for the pictures a mod file holds nearly whole.
///
/// ```text
/// Wrote MODS/mine.gtmod. It holds all of cars/gt4-x/textures/t03.png.
/// ```
fn whole_line(whole: &[String]) -> String {
    match whole {
        [] => String::new(),
        [one] => format!(" It holds all of {one}."),
        [first, ..] => format!(" It holds all of {} pictures, {first} the first.", whole.len()),
    }
}

/// What is wrong with the `mod.txt` of `folder`, written into its `check.txt` too (a folder whose game cannot be
/// read has no check command to run). The line to show.
pub fn manifest_faults(folder: &Path) -> String {
    let (_, faults, _) = source(folder);
    let first = faults.0.iter().find(|f| f.level == modfile::Level::Error).map(ToString::to_string);
    match write_check(folder, &faults) {
        Ok(()) => first.unwrap_or_else(|| check_line(folder, &faults)),
        Err(e) => e,
    }
}

/// The setting of a folder mod's install step that holds the folder's own mark (`mod.txt` `id`).
pub const SETTING_FOLDER: &str = "folder";

/// The identity a folder mod's items are kept under: the install's serial and a hash no disc gets (the stock
/// disc, the tag and the word `folder`), so a disc mod of the same tag is never taken for this folder's install.
fn folder_disc(stock: &str, edn: &Edition) -> String {
    let h = sha256(format!("{stock}{}{}{}folder", ed::MARK, edn.tag, ed::MARK).as_bytes());
    let serial = stock.split('#').next().unwrap_or_default();
    format!("{serial}#{:02x}{:02x}{:02x}{:02x}", h[0], h[1], h[2], h[3])
}

/// The mark of the folder the installed mod `tag` came from (None: no item of it has one).
fn installed_folder(stock: &Installed<'_>, tag: &str) -> Option<String> {
    let ids = stock.catalog.cars.iter().map(|c| &c.id).chain(stock.catalog.courses.iter().map(|c| &c.id));
    let id = { ids }.find(|id| ed::tag_of(id) == Some(tag))?;
    let o: Origin = ed::record(stock.vol, id, Kind::Origin).ok()?;
    o.made_by.into_iter().flat_map(|s| s.settings).find(|(k, _)| k == SETTING_FOLDER).map(|(_, v)| v)
}

/// Whether mod `m` (`file`: it is a mod file, whose `mod.txt` nobody can edit) can go into the install under its
/// tag: the tag is free, or it is this folder's own earlier install. What Check and Install both say otherwise goes to `faults`. With no error: the edition, the install
/// and the identity its items get.
fn tag_ready<'a>(vol: &'a Volume, volume: VolumeName, (m, file): (&Manifest, bool), faults: &mut Faults) -> Option<(Edition, Installed<'a>, String)> {
    if faults.stops() {
        return None;
    }
    let edn = match Edition::new(&m.tag, &m.name) {
        Ok(e) => e,
        Err(e) => {
            faults.error(manifest::FILE, format!("{}.", e.0));
            return None;
        }
    };
    let stock = match stock(vol, volume) {
        Ok(s) => s,
        Err(e) => {
            faults.error(manifest::FILE, format!("{}.", e.0));
            return None;
        }
    };
    let disc = folder_disc(&stock.disc, &edn);
    let (other_kind, other_folder) = tag_faults(&edn.tag, file);
    match stock.editions.get(&edn.tag) {
        Some(d) if *d != disc => {
            faults.error(manifest::FILE, other_kind);
            return None;
        }
        // (an install with no mark is not taken for this folder's own)
        Some(_) if installed_folder(&stock, &edn.tag).as_deref() != Some(m.folder_id.as_str()) => {
            faults.error(manifest::FILE, other_folder);
            return None;
        }
        Some(_) => faults.warning(
            manifest::FILE,
            replaces_line(&edn.label),
        ),
        None => {}
    }
    Some((edn, stock, disc))
}

/// What is said when the tag is taken: by an installed mod of another kind, and by another mod folder or file.
/// The `mod.txt` of a mod file is inside it: its reader is not told to change a line there.
fn tag_faults(tag: &str, file: bool) -> (String, String) {
    match file {
        true => (
            format!("the tag '{tag}' belongs to an installed mod. Remove that mod first."),
            format!("another mod is installed under the tag '{tag}'. Remove that mod first."),
        ),
        false => (
            format!("the tag '{tag}' belongs to an installed mod. Change the tag line in mod.txt."),
            format!("another mod folder is installed under the tag '{tag}'. Change the tag line in mod.txt, or remove that mod first."),
        ),
    }
}

/// The tag and label of the mod in `folder`, for the command that adds it.
pub fn edition_of(folder: &Path) -> Result<Edition, String> {
    let (m, faults) = manifest_of(folder);
    if let Some(f) = faults.0.iter().find(|f| f.level == modfile::Level::Error) {
        return Err(f.to_string());
    }
    Edition::new(&m.tag, &m.name).map_err(|e| e.0)
}

/// The game (`gt2`) the mod in `folder` is for, its tag and the name its items are shown under.
pub fn named(folder: &Path) -> Result<[String; 3], String> {
    let (m, faults) = manifest_of(folder);
    if let Some(f) = faults.0.iter().find(|f| f.level == modfile::Level::Error) {
        return Err(f.to_string());
    }
    let e = Edition::new(&m.tag, &m.name).map_err(|e| e.0)?;
    Ok([m.game, e.tag, e.label])
}

/// What the install says a mod is compared with, as the title's own disc reader opens it.
fn stock(vol: &Volume, volume: VolumeName) -> Result<Installed<'_>, Error> {
    let name = volume.dir().to_uppercase();
    match volume {
        VolumeName::Gt1 => Installed::open(vol, &name, &title_gt1::edition::tool(), None),
        VolumeName::Gt2 => title_gt2::edition::Stock::open(vol).map(|s| s.base),
        VolumeName::Gt3 => Installed::open(vol, &name, &title_gt3::edition::tool(), None),
        VolumeName::Gt4 => Installed::open(vol, &name, &title_gt4::edition::tool(), None),
        _ => Err(Error("no mods for this".into())),
    }
}

/// The folder commands of `mod <content folder> <title> ...` (None: another word).
pub fn command(content: &Path, rest: &[String]) -> Option<Result<String, String>> {
    let word = |k: usize| rest.get(k).map(String::as_str).unwrap_or_default();
    let run = |f: &dyn Fn(&Path, VolumeName) -> Result<String, String>| {
        let volume = crate::all::with_mods(word(0)).ok_or("Mods can be added to gt1, gt2, gt3 and gt4.")?;
        f(&crate::all::newest(content, volume.dir()), volume)
    };
    match (word(1), word(2)) {
        ("export", id) if !id.is_empty() && word(3) == "to" && !word(4).is_empty() => Some(run(&|root, v| {
            let name = rest.windows(2).find(|w| w[0] == "name").map(|w| w[1].as_str());
            export(root, v, id, Path::new(word(4)), name)
        })),
        ("check", folder) if !folder.is_empty() => Some(run(&|root, v| check(root, v, Path::new(folder)).map(|c| c.0))),
        ("pack", folder) if !folder.is_empty() => Some(run(&|root, v| share(root, v, Path::new(folder)))),
        ("export" | "check" | "pack", _) => Some(Err(
            "mod <content folder> gt1|gt2|gt3|gt4 export <content id> to <mod folder> [name <text>] | check <mod folder or file> | pack <mod folder>".into(),
        )),
        _ => None,
    }
}

/// 16 hex digits over what the mod changed: another edit under the same tag is another value.
fn edit_hash(x: &Examined) -> String {
    let cars = x.cars.iter().map(|(_, edit, done)| {
        (encode_blocks(&done.car).unwrap_or_default(), encode_blocks(&done.textures).unwrap_or_default(), edit.rows.as_slice())
    });
    // (a track's head and textures: what a track mod changes)
    let tracks = x.tracks.iter().map(|(r, _)| (encode_blocks(&r.course).unwrap_or_default(), encode_blocks(&r.textures).unwrap_or_default(), &[][..]));
    edit_mark(cars.chain(tracks))
}

/// [`edit_hash`] over each car's stored record, stored textures and changed GT2 rows. The rows are in it because
/// most of them (dampers, stabilizers, the brake balance) reach no field of the car record, and the race reads
/// them all. A car with no changed row gives what it gave before rows were in it.
fn edit_mark<'a>(cars: impl Iterator<Item = (Vec<u8>, Vec<u8>, &'a [modfile::specs::RowEdit])>) -> String {
    let mut all = Vec::new();
    for (car, textures, rows) in cars {
        all.extend(sha256(&car));
        all.extend(sha256(&textures));
        if !rows.is_empty() {
            // (sorted: the order of the lines in the file is no change)
            let mut lines: Vec<String> = rows.iter().map(|r| format!("{}.{}={}\n", r.slot, r.field, r.value)).collect();
            lines.sort();
            all.extend(sha256(lines.concat().as_bytes()));
        }
    }
    sha256(&all)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks the mod folder, then installs its changed cars into the `volume` install under `root` (with `to`, into a
/// copy made there), as [`edition::run`] does a disc's.
pub fn add(
    folder: &Path,
    volume: VolumeName,
    (root, to): (&Path, Option<&Path>),
    (threads, decided): (usize, &Decided),
    dry: bool,
) -> Result<(), String> {
    let vol = open(root, volume)?;
    let mut faults = Faults::default();
    let x = examine(&vol, volume, folder, &mut faults);
    // The tag: free, or this mod's own earlier install.
    let made_by = x.cars.first().map(|c| &c.0.origin).or(x.tracks.first().map(|t| &t.1));
    let tool = made_by.and_then(|o| o.made_by.first()).map(|s| s.tool.clone());
    let ready = tag_ready(&vol, volume, (&x.m, is_pack(folder)), &mut faults);
    write_check(folder, &faults)?;
    for f in &faults.0 {
        println!("C\t{}\t{:?}\t{f}", volume.dir(), f.level);
    }
    let Some((edn, stock, disc)) = ready else {
        return Err(check_line(folder, &faults));
    };
    let (edn, stock) = (&edn, &stock);
    let Some(tool) = tool else { return Err("nothing to install".into()) };
    let mut step = Step { tool, settings: Vec::new() };
    step.settings.push((SETTING_EDIT.to_string(), edit_hash(&x)));
    step.settings.push((SETTING_FOLDER.to_string(), x.m.folder_id.clone()));
    let classic = x.rows.as_ref().and_then(|rows| {
        let mut c = classic(&vol, volume)?;
        c.id = edn.id(CARS_ID);
        c.cars = Some(rows.clone());
        Some(c)
    });
    // (GT2: an edition's cars are looked up in its own rows record, changed rows or not)
    let classic = classic.or_else(|| {
        let mut c = self::classic(&vol, volume).filter(|_| !x.cars.is_empty())?;
        c.id = edn.id(CARS_ID);
        Some(c)
    });
    let tune = |c: &Car| c.tuning.clone();
    let build = |each: &mut dyn FnMut(Item) -> Result<(), Error>| -> Result<Outcome, Error> {
        // (GT2's courses carry their lines in their classic block; the others' are made from the road, as at install)
        let line: Option<ovol::models::records::race_lines::Liner<'_>> = match volume {
            VolumeName::Gt2 => None,
            _ => Some(&course::race_lines::make),
        };
        let (made, which) = (step.clone(), Which::Every);
        let with = With { ed: edn, which, step: made, tune: &tune, line, always: true, decided };
        let mut add = Adder::new(with, stock)?;
        for (k, (b, _, done)) in x.cars.iter().enumerate() {
            each(Item::At(k, x.cars.len()))?;
            let id = b.car.id.clone();
            let sound = match &b.car.engine_sound {
                Some(s) => Some((s.part.clone(), sound_hash(stock.vol, &s.part)?)),
                None => None,
            };
            let origin = Origin {
                made_by: vec![step.clone()],
                inputs: Vec::new(),
                parts: Vec::new(),
                found_on: vec![Found { disc: disc.clone(), code: id.clone() }],
            };
            let c = CarIn { code: id, car: done.car.clone(), textures: done.textures.clone(), origin, sound };
            add.car(c, &|_| {}, each)?;
        }
        for (k, (recs, _)) in x.tracks.iter().enumerate() {
            each(Item::At(x.cars.len() + k, x.cars.len() + x.tracks.len()))?;
            let id = recs.course.id.clone();
            let origin = Origin {
                made_by: vec![step.clone()],
                inputs: Vec::new(),
                parts: Vec::new(),
                found_on: vec![Found { disc: disc.clone(), code: id.clone() }],
            };
            // (its line of the catalog is the base's, with the names the mod gave it)
            let Some(mut line) = stock.catalog.courses.iter().find(|c| c.id == id).cloned() else {
                return Err(Error(format!("{id}: not in the installed catalog")));
            };
            line.names = recs.course.names.clone();
            let records = CourseRecords {
                course: recs.course.clone(),
                physics: recs.physics.clone(),
                textures: recs.textures.clone(),
                cells: recs.cells.clone(),
                map: recs.map.clone(),
                classic: recs.classic.clone(),
            };
            add.course(CourseIn { code: id, records, origin, line, offered: None }, each)?;
        }
        if let Some(c) = &classic {
            let mut s = add.step();
            s.settings.retain(|k| k.0 != SETTING_EDIT);
            let o = Origin {
                made_by: vec![s],
                inputs: Vec::new(),
                parts: Vec::new(),
                found_on: vec![Found { disc: disc.clone(), code: CARS_ID.to_string() }],
            };
            let enc = |e: Result<Vec<u8>, Error>| e.map_err(|e| Error(format!("{}: {}", c.id, e.0)));
            each(Item::Records(
                edn.classic_file(),
                vec![
                    (c.id.clone(), Kind::Gt2Classic, 0, enc(encode_blocks(c))?),
                    (c.id.clone(), Kind::Origin, 0, enc(encode_blocks(&o))?),
                ],
            ))?;
        }
        Ok(add.finish())
    };
    let src = Source {
        volume,
        disc: disc.clone(),
        part_id: edition::part_id_of(volume),
        tool: ("ovol-install mod-folder", 1),
        stock: (stock.disc.clone(), stock.editions.clone()),
        files: &|_, _| Ok(Vec::new()),
        build: &build,
    };
    let tune_none = |_: &Car| None;
    let how = How { ed: edn, which: Which::Every, tune: &tune_none, threads, dry, decided };
    let ready = edition::gather(&src, &vol, root, &how)?;
    drop(vol);
    ready.map_or(Ok(()), |r| edition::write(r, root, to, edn))
}

#[cfg(test)]
mod tests;
