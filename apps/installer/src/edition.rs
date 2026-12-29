//! `ovol-install <disc> <ovol folder> edition <tag> [label <text>]`: a disc's own cars and courses beside the installed
//! game's ([`title_gt2::edition`] and [`title_gt4::edition`] say which and why). A partial
//! install of the title's volume: it writes the edition's own files and the catalog, and into an installed car that is
//! also on the disc only a new `Origin`. An installed course that is also on the disc stays as it is. A second run of the
//! same tag replaces the first; [`take_out`] undoes one. A disc with nothing new on it is an error and writes nothing.
//!
//! **Beside the install.** With `to <folder>` the install is only read: the folder gets a copy of it with the change made
//! (the game's Library page: the game has the installed files open, [`crate::all::change`]). The content files that stay
//! as they are, are links to the same bytes where the disk can do that, so it takes no room and no time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ovol::compression::store_many;
use ovol::format::Error;
use ovol::format::codec::encode_blocks;
use title_disc::image::Image;
use ovol::io::read::{ContentFile, Volume};
use ovol::io::write::{Installer, Writer};
use ovol::models::container::entry::Stored;
use ovol::models::container::file::Contents;
use ovol::models::container::header::LEVEL_INSTALL;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::{LockNote, VolumeName};
use ovol::models::records::car::Car;
use ovol::models::records::tuning::Tuning;
use ovol::models::records::catalog::{CATALOG_FILE, CATALOG_ID, Catalog, SETTING_LABEL};
use ovol::models::records::gt2_classic::{EVENT_RULES_ID, Gt2Classic};
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use catalog::courses::{Entry, NO_FINISH, left_out};
use course::race_lines;
use title_disc::addon::{CourseFound, Installed, Which};
use title_disc::edition::{self, Class, Edition, Item, Line, Outcome};
use ovol::insert::Decided;
use title_gt2::vol::Gt2Disc;
use title_gt4::vol::Gt4Disc;

use crate::stored;

/// The disc the `volume` volume under `root` was installed from and its editions (tag, label); None: no install of it.
pub fn installed(root: &Path, volume: VolumeName) -> Option<(String, Vec<(String, String)>)> {
    let vol = Volume::open(&root.join(volume.dir())).ok()?;
    let origin = |id: &str| edition::record::<Origin>(&vol, id, Kind::Origin).ok();
    let cars = files_of(&vol.dir, CARS).ok()?;
    let first = match volume {
        VolumeName::Gt2 => title_gt2::install::INSTALL_ID.to_string(),
        _ => cars.iter().map(|f| stem(f)).find(|id| edition::tag_of(id).is_none())?,
    };
    let disc = origin(&first)?.found_on.first()?.disc.clone();
    let mut editions = BTreeMap::new();
    for f in cars.into_iter().chain(files_of(&vol.dir, COURSES).ok()?) {
        let id = stem(&f);
        let Some(tag) = edition::tag_of(&id).map(str::to_string) else {
            continue;
        };
        if let std::collections::btree_map::Entry::Vacant(e) = editions.entry(tag) {
            let label = origin(&id).and_then(|o| {
                let s = o.made_by.into_iter().flat_map(|s| s.settings);
                s.into_iter().find(|(k, _)| k == SETTING_LABEL).map(|(_, v)| v)
            });
            let label = label.unwrap_or_else(|| e.key().clone());
            e.insert(label);
        }
    }
    Some((disc, editions.into_iter().collect()))
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The folders an edition has a file per item in.
const CARS: &str = "cars";
const COURSES: &str = "courses";

/// The content files in folder `of` of a volume.
fn files_of(vol: &Path, of: &str) -> Result<Vec<PathBuf>, String> {
    let dir = vol.join(of);
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ovf"))
        .collect();
    v.sort();
    Ok(v)
}

/// The items of edition `ed` in a volume: its cars' and its courses' IDs.
fn items(vol: &Path, ed: &Edition) -> Result<[Vec<String>; 2], String> {
    let of = |folder| -> Result<Vec<String>, String> {
        Ok(files_of(vol, folder)?.iter().map(|p| stem(p)).filter(|id| ed.holds(id)).collect())
    };
    Ok([of(CARS)?, of(COURSES)?])
}

/// The files of edition `ed` in the volume at `dir` (paths in it); `parts`: what its discs' part IDs start with.
fn own_files(dir: &Path, ed: &Edition, parts: Option<&str>) -> Result<BTreeSet<String>, String> {
    let [cars, courses] = items(dir, ed)?;
    let mut v: BTreeSet<String> = cars.iter().map(|id| format!("{CARS}/{id}.ovf")).collect();
    v.extend(courses.iter().map(|id| format!("{COURSES}/{id}.ovf")));
    v.extend([ed.classic_file(), ed.sound_file()].into_iter().filter(|f| dir.join(f).is_file()));
    let Some(parts) = parts else { return Ok(v) };
    for e in std::fs::read_dir(dir.join("discs")).map_err(|e| format!("{}: {e}", dir.display()))?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(parts) {
            v.insert(format!("discs/{name}"));
        }
    }
    Ok(v)
}

/// The identity an edition's disc is kept under: `disc`, its own (a serial and a hash of the list of its files), unless
/// the install or another edition has that one. A mod that changes files without moving one has its game's, and GT1 discs
/// are only told apart by their serial, so this one's then has the tag in its hash.
pub(crate) fn disc_of(disc: &str, stock: &str, editions: &BTreeMap<String, String>, ed: &Edition) -> String {
    if disc != stock && !editions.iter().any(|(t, d)| *t != ed.tag && d == disc) {
        return disc.to_string();
    }
    let h = ovol::format::sha256(format!("{disc}{}{}", edition::MARK, ed.tag).as_bytes());
    let serial = disc.split('#').next().unwrap_or_default();
    format!("{serial}#{:02x}{:02x}{:02x}{:02x}", h[0], h[1], h[2], h[3])
}

/// A content file's entries as stored, with the record at `key` replaced by `data`.
fn with_record(path: &Path, key: &Key, kind: Kind, data: &[u8]) -> Result<Contents, String> {
    let f = ContentFile::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut c = Contents::new();
    for e in f.info.entries.iter().filter(|e| e.key != *key) {
        let bytes = f.read(e).map_err(|err| format!("{}: {err}", path.display()))?;
        c.insert(
            e.key.clone(),
            Stored {
                kind_version: e.kind_version,
                bytes,
                unpacked: e.unpacked,
                sha_unpacked: e.sha_unpacked,
            },
        );
    }
    for bytes in store_many(&[data], LEVEL_INSTALL, 1).map_err(|e| format!("{}: {e}", path.display()))? {
        c.insert(key.clone(), stored(kind, data, bytes));
    }
    Ok(c)
}

/// What the install of an edition needs of its title's disc.
pub(crate) struct Source<'a> {
    pub(crate) volume: VolumeName,
    /// The disc's identity, and what the title calls one of its parts.
    pub(crate) disc: String,
    pub(crate) part_id: fn(&str, &str) -> String,
    /// The tool that stores disc parts, and its version.
    pub(crate) tool: (&'static str, u32),
    /// The disc the title is installed from, and the installed editions: tag, its disc.
    pub(crate) stock: (String, BTreeMap<String, String>),
    /// The named files of one part.
    pub(crate) files: &'a FilesOf<'a>,
    /// Builds the edition.
    pub(crate) build: &'a Build<'a>,
}

type FilesOf<'a> = dyn Fn(&str, &[String]) -> Result<Vec<(String, Vec<u8>)>, Error> + 'a;
type Build<'a> = dyn Fn(&mut dyn FnMut(Item) -> Result<(), Error>) -> Result<Outcome, Error> + 'a;

/// A disc part holding `names` of `part` (an `Origin`, then source file `k` = its input `k`, as a whole part).
fn part_contents(src: &Source, id: &str, part: &str, names: &[String], threads: usize) -> Result<Contents, Error> {
    let files = (src.files)(part, names)?;
    if files.len() != names.len() {
        return Err(Error(format!("{id}: {} of {} files on the disc", files.len(), names.len())));
    }
    let origin = Origin {
        made_by: vec![Step {
            tool: Tool {
                name: src.tool.0.into(),
                version: Some(src.tool.1),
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
            disc: src.disc.clone(),
            code: part.to_string(),
        }],
    };
    let o = encode_blocks(&origin)?;
    let mut datas: Vec<&[u8]> = vec![&o];
    datas.extend(files.iter().map(|(_, b)| b.as_slice()));
    let packed = store_many(&datas, LEVEL_INSTALL, threads).map_err(|e| Error(format!("{id}: {e}")))?;
    let mut c = Contents::new();
    for (k, (d, bytes)) in datas.iter().zip(packed).enumerate() {
        let (kind, sub) = match k {
            0 => (Kind::Origin, 0),
            _ => (Kind::Source, k as u32 - 1),
        };
        c.insert(
            Key {
                id: id.to_string(),
                kind: kind.tag(),
                sub,
            },
            stored(kind, d, bytes),
        );
    }
    Ok(c)
}

/// `from`, a title's folder, copied to the new folder `to` but for the content files in `without` (paths in its volume
/// `volume`): those are written anew. A content file is a link to the same bytes where that works (a file here is always
/// replaced whole, never written into); everything else is copied.
fn copy_beside(from: &Path, to: &Path, volume: VolumeName, without: &BTreeSet<String>) -> Result<(), String> {
    fn folder(from: &Path, to: &Path, rel: &str, skip: &dyn Fn(&str) -> bool) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let (a, b) = (e.path(), to.join(e.file_name()));
            let rel = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if a.is_dir() {
                folder(&a, &b, &rel, skip)?;
            } else if !skip(&rel) {
                let linked = name.ends_with(".ovf") && std::fs::hard_link(&a, &b).is_ok();
                if !linked {
                    std::fs::copy(&a, &b)?;
                }
            }
        }
        Ok(())
    }
    let mine = format!("{}/", volume.dir());
    let skip = |rel: &str| rel.strip_prefix(&mine).is_some_and(|r| without.contains(r));
    folder(from, to, "", &skip).map_err(|e| format!("{}: {e}", to.display()))
}

/// The folder the change is written into: `root` itself, or the copy of it at `to` (which must not be there yet).
fn target<'a>(root: &'a Path, to: Option<&'a Path>, volume: VolumeName, without: &BTreeSet<String>) -> Result<&'a Path, String> {
    let Some(to) = to else { return Ok(root) };
    if to.exists() {
        return Err(format!("{}: is there already", to.display()));
    }
    copy_beside(root, to, volume, without)?;
    Ok(to)
}

fn told(class: &Class) -> (&'static str, String) {
    match class {
        Class::Same(id) => ("same", id.clone()),
        Class::Changed(d) => ("changed", d.join(",")),
        Class::New => ("new", String::new()),
    }
}

/// One course as the `report` option prints it.
fn report_course(c: &CourseFound) {
    let (class, what) = told(&c.class);
    println!("T\t{}\t{class}\t{what}\t{}\t{}", c.code, c.name, if c.added { "added" } else { "not added" });
}

/// One car as the `report` option prints it.
fn report(l: &Line) {
    let (class, what) = told(&l.class);
    println!(
        "C\t{}\t{class}\t{what}\t{}\t{}\t{}\t{}\t{}",
        l.code,
        if l.filled { "car" } else { "body" },
        l.name,
        l.maker.as_deref().unwrap_or("-"),
        l.maker_from,
        if l.added { "added" } else { "not added" }
    );
}

/// How many cars and how many courses are added.
fn added(sum: &Outcome) -> (usize, usize) {
    (sum.lines.iter().filter(|l| l.added).count(), sum.courses.iter().filter(|c| c.added).count())
}

/// How many of the added courses Arcade Mode lists: the number the game tells the player ([`catalog::courses::left_out`]).
fn to_pick(vol: &Volume, volume: VolumeName, ed: &Edition, sum: &Outcome) -> usize {
    let rules = edition::record::<Gt2Classic>(vol, EVENT_RULES_ID, Kind::Gt2Classic).ok();
    let gt2: BTreeSet<String> = rules.and_then(|r| r.arcade_courses).into_iter().flatten().map(|c| c.id).collect();
    let mine = sum.catalog.courses.iter().filter(|l| ed.holds(&l.id) && !sum.not_offered.contains(&l.id));
    let listed = mine.filter(|l| {
        let id = l.id.split(edition::MARK).next().unwrap_or(&l.id);
        let e = Entry { root: 0, volume, line: (*l).clone() };
        let base = catalog::courses::base_name(l, &sum.catalog.courses);
        !NO_FINISH.contains(&id) && left_out(&e, &gt2, base.as_deref()).is_none()
    });
    listed.count()
}

/// The `A` line has the courses a player can pick, `tracks` of them; the `I` line before it all of them.
fn summary(t: &str, tag: &str, sum: &Outcome, tracks: usize) {
    let lines = &sum.lines;
    for (what, filled) in [("cars with a database row", true), ("race bodies and models with no row", false)] {
        let of: Vec<&Line> = lines.iter().filter(|l| l.filled == filled).collect();
        if of.is_empty() {
            continue;
        }
        let n = |f: &dyn Fn(&Class) -> bool| of.iter().filter(|l| f(&l.class)).count();
        let has = |d: &[String], r: &[&str]| d.iter().any(|x| r.contains(&x.as_str()));
        let drawn = ["model.day", "model.night", "paint"];
        println!(
            "I\t{t}\tedition {tag}\t{} {what}: {} the same as an installed car, {} changed in model or paint, {} in specs or sound only, {} new",
            of.len(),
            n(&|c| matches!(c, Class::Same(_))),
            n(&|c| matches!(c, Class::Changed(d) if has(d, &drawn))),
            n(&|c| matches!(c, Class::Changed(d) if !has(d, &drawn))),
            n(&|c| matches!(c, Class::New)),
        );
    }
    let of = &sum.courses;
    let n = |f: &dyn Fn(&Class) -> bool| of.iter().filter(|c| f(&c.class)).count();
    println!(
        "I\t{t}\tedition {tag}\t{} courses: {} the same as an installed course, {} changed, {} new; {tracks} of the {} added are in Arcade Mode",
        of.len(),
        n(&|c| matches!(c, Class::Same(_))),
        n(&|c| matches!(c, Class::Changed(_))),
        n(&|c| matches!(c, Class::New)),
        added(sum).1,
    );
    println!("A\t{t}\tedition {tag}\t{}\tcars added\t{tracks}\tcourses added", added(sum).0);
}

/// How an edition is made: its tag and label, which cars are added, the cars' part options, the threads, and `dry`: only
/// compared, with a `C` line per car and a `T` line per course, nothing written.
pub struct How<'a> {
    pub ed: &'a Edition,
    pub which: Which,
    pub tune: &'a dyn Fn(&Car) -> Option<Tuning>,
    pub threads: usize,
    pub dry: bool,
    /// What the installers take from the `game` volume.
    pub decided: &'a Decided,
}

/// Installs the cars and courses of `img`, a disc of `title`, as an edition into that title's volume under `root`; with
/// `to`, into a copy of `root` made there (module docs).
pub fn run(img: &Image, title: VolumeName, (root, to): (&Path, Option<&Path>), how: &How) -> Result<(), String> {
    let (ed, name) = (how.ed, title.dir().to_uppercase());
    let dir = root.join(title.dir());
    let open = || {
        if !dir.is_dir() {
            return Err(format!("{}: no {name} install: install {name} from your own disc first, then add the mod", root.display()));
        }
        Volume::open(&dir).map_err(|e| format!("{}: {e}", dir.display()))
    };
    // (the volume is closed again before anything is written: Windows does not replace an open file)
    let ready = match title {
        VolumeName::Gt2 => {
            use title_gt2::{edition, parts};
            let gt2 = Gt2Disc::open(img).map_err(|e| e.0)?;
            let disc = parts::identity(&gt2).map_err(|e| e.0)?;
            let vol = open()?;
            let stock = edition::Stock::open(&vol).map_err(|e| e.0)?;
            let disc = disc_of(&disc, &stock.base.disc, &stock.base.editions, ed);
            let src = Source {
                volume: title,
                part_id: parts::part_id,
                tool: (parts::TOOL, parts::VERSION),
                stock: (stock.base.disc.clone(), stock.base.editions.clone()),
                files: &|part, names| {
                    let all = parts::part_files(&gt2, img, part)?;
                    Ok(all.into_iter().filter(|(n, _)| names.contains(n)).collect())
                },
                build: &|each| edition::run(&gt2, &disc, (ed, how.decided), &stock, each),
                disc: disc.clone(),
            };
            gather(&src, &vol, root, how)?
        }
        VolumeName::Gt4 => {
            use title_gt4::{edition, install, parts};
            let gt4 = Gt4Disc::open(img).map_err(|e| e.0)?;
            let disc = parts::identity(&gt4).map_err(|e| e.0)?;
            let listing = parts::listing(&gt4, img).map_err(|e| e.0)?;
            let vol = open()?;
            let stock = Installed::open(&vol, &name, &edition::tool(), None).map_err(|e| e.0)?;
            let disc = disc_of(&disc, &stock.disc, &stock.editions, ed);
            let src = Source {
                volume: title,
                part_id: parts::part_id,
                tool: (install::TOOL, install::VERSION),
                stock: (stock.disc.clone(), stock.editions.clone()),
                files: &|part, names| {
                    let of = listing.get(part).map(Vec::as_slice).unwrap_or_default();
                    let of: Vec<_> = of.iter().filter(|(n, _)| names.binary_search(n).is_ok()).cloned().collect();
                    parts::part_files(&gt4, img, &of)
                },
                build: &|each| {
                    let with = (how.tune, &race_lines::make as _, how.decided);
                    edition::run(&gt4, &disc, &listing, (ed, how.which), &stock, with, each)
                },
                disc: disc.clone(),
            };
            gather(&src, &vol, root, how)?
        }
        VolumeName::Gt3 => {
            use title_gt3::{edition, install, parts};
            let gt3 = title_gt3::vol::Gt3Disc::open(img).map_err(|e| e.0)?;
            let disc = parts::identity(&gt3).map_err(|e| e.0)?;
            let listing = parts::parts(&gt3);
            let vol = open()?;
            let stock = Installed::open(&vol, &name, &edition::tool(), None).map_err(|e| e.0)?;
            let disc = disc_of(&disc, &stock.disc, &stock.editions, ed);
            let src = Source {
                volume: title,
                part_id: parts::part_id,
                tool: (install::TOOL, install::VERSION),
                stock: (stock.disc.clone(), stock.editions.clone()),
                files: &|_, names| names.iter().map(|n| Ok((n.clone(), parts::file(&gt3, n)?))).collect(),
                build: &|each| {
                    let with = (how.tune, &race_lines::make as _, how.decided);
                    edition::run(&gt3, &disc, &listing, (ed, how.which), &stock, with, each)
                },
                disc: disc.clone(),
            };
            gather(&src, &vol, root, how)?
        }
        VolumeName::Gt1 => {
            use title_gt1::{edition, install, parts};
            let gt1 = title_gt1::disc::Gt1Disc::open(img).map_err(|e| e.0)?;
            let vol = open()?;
            let stock = Installed::open(&vol, &name, &edition::tool(), None).map_err(|e| e.0)?;
            let disc = disc_of(&parts::identity(&gt1), &stock.disc, &stock.editions, ed);
            let src = Source {
                volume: title,
                part_id: parts::part_id,
                tool: (install::TOOL, install::VERSION),
                stock: (stock.disc.clone(), stock.editions.clone()),
                files: &|part, _| parts::part_files(&gt1, part),
                build: &|each| {
                    let with = (how.tune, &race_lines::make as _, how.decided);
                    edition::run(&gt1, &disc, (ed, how.which), &stock, with, each)
                },
                disc: disc.clone(),
            };
            gather(&src, &vol, root, how)?
        }
        VolumeName::Gtl | VolumeName::Meta | VolumeName::Game => return Err("no mods for this".into()),
    };
    ready.map_or(Ok(()), |r| write(r, root, to, ed))
}

/// An edition built and compared, ready to write: nothing of the installed volume is open any more.
pub(crate) struct Ready {
    volume: VolumeName,
    built: Vec<(String, Contents)>,
    /// The installed cars whose `Origin` changes.
    found: Vec<(String, Contents)>,
    catalog: Contents,
    /// The files of the edition's earlier install.
    old: BTreeSet<String>,
    sum: Outcome,
    /// How many of its courses a player can pick.
    tracks: usize,
}

/// Builds and compares the edition (None: `dry`, only reported).
pub(crate) fn gather(src: &Source, vol: &Volume, root: &Path, how: &How) -> Result<Option<Ready>, String> {
    let &How { ed, threads, dry, .. } = how;
    let (t, disc) = (src.volume.dir(), &src.disc);
    let dir = root.join(t);
    let (from, editions) = &src.stock;
    println!("I\t{t}\t{disc}\tedition {}\tbeside {from}", ed.tag);
    // what an earlier run of this tag wrote, and the disc it read
    let before = editions.get(&ed.tag).cloned();
    // (the game's own disc parts are never an edition's to remove)
    if before.as_ref() == Some(from) {
        return Err(format!("{}: its origin names the game's own disc: nothing changed", ed.tag));
    }
    let parts = before.as_ref().map(|d| (src.part_id)(d, ""));
    let old = own_files(&dir, ed, parts.as_deref())?;
    let cars = files_of(&dir, CARS)?;
    // everything is built before the first file changes: a disc that does not read leaves the volume as it was
    let mut built: Vec<(String, Contents)> = Vec::new();
    let mut each = |item: Item| -> Result<(), Error> {
        if let Item::At(k, n) = item {
            println!("P\t{t}\t{k}\t{n}");
            return Ok(());
        }
        if dry {
            return Ok(());
        }
        match item {
            Item::At(..) => {}
            Item::Records(path, records) => {
                let datas: Vec<&[u8]> = records.iter().map(|(_, _, _, d)| d.as_slice()).collect();
                let packed = store_many(&datas, LEVEL_INSTALL, threads).map_err(|e| Error(format!("{path}: {e}")))?;
                let mut c = Contents::new();
                for ((id, kind, sub, d), bytes) in records.iter().zip(packed) {
                    c.insert(
                        Key {
                            id: id.clone(),
                            kind: kind.tag(),
                            sub: *sub,
                        },
                        stored(*kind, d, bytes),
                    );
                }
                built.push((path, c));
            }
            Item::Part(id, part, names) => {
                let c = part_contents(src, &id, &part, &names, threads)?;
                built.push((format!("discs/{id}.ovf"), c));
            }
        }
        Ok(())
    };
    let sum = (src.build)(&mut each).map_err(|e| e.0)?;
    for n in &sum.notes {
        println!("N\t{t}\t{n}");
    }
    for n in &sum.left_out {
        println!("L\t{t}\t{n}");
    }
    if dry {
        sum.lines.iter().for_each(report);
        sum.courses.iter().for_each(report_course);
        summary(t, &ed.tag, &sum, to_pick(vol, src.volume, ed, &sum));
        println!("I\t{t}\tedition {}\t{} engine sound sets of its own\treport only: nothing written", ed.tag, sum.sets);
        return Ok(None);
    }
    if added(&sum) == (0, 0) {
        let some = sum.lines.iter().map(|l| &l.class).chain(sum.courses.iter().map(|c| &c.class));
        return Err(match some.count() {
            0 => "no car and no track could be read from this image".into(),
            _ => "nothing new was found: its cars and tracks are in the game already".to_string(),
        });
    }
    let found = found_on(vol, &cars, ed, &[Some(disc), before.as_ref()], &|id, o| {
        o.extend(sum.also.get(id).into_iter().flatten().map(|code| Found { disc: disc.clone(), code: code.clone() }));
    })?;
    let catalog = catalog_with(&dir, &sum.catalog)?;
    Ok(Some(Ready {
        tracks: to_pick(vol, src.volume, ed, &sum),
        volume: src.volume,
        built,
        found,
        catalog,
        old,
        sum,
    }))
}

/// The installed cars `cars` (and other editions' cars) whose discs change: those in `gone` are taken from each car's
/// `found_on` and `add` puts in what comes. Only the files that are not the same after it.
fn found_on(
    vol: &Volume,
    cars: &[PathBuf],
    ed: &Edition,
    gone: &[Option<&String>],
    add: &dyn Fn(&str, &mut Vec<Found>),
) -> Result<Vec<(String, Contents)>, String> {
    let mut found = Vec::new();
    for p in cars {
        let id = stem(p);
        if ed.holds(&id) {
            continue;
        }
        let key = Key {
            id: id.clone(),
            kind: Kind::Origin.tag(),
            sub: 0,
        };
        let mut o: Origin = vol
            .read_record(&key)
            .ok_or_else(|| format!("{id}: no origin"))?
            .map_err(|e| format!("{id}: {e}"))?;
        let was = o.found_on.clone();
        let first = o.found_on.first().cloned();
        o.found_on.retain(|f| Some(f) == first.as_ref() || !gone.contains(&Some(&f.disc)));
        add(&id, &mut o.found_on);
        if o.found_on != was {
            let d = encode_blocks(&o).map_err(|e| format!("{id}: origin: {}", e.0))?;
            found.push((format!("cars/{id}.ovf"), with_record(p, &key, Kind::Origin, &d)?));
        }
    }
    Ok(found)
}

/// What a title calls a disc's part.
pub(crate) fn part_id_of(volume: VolumeName) -> fn(&str, &str) -> String {
    match volume {
        VolumeName::Gt1 => title_gt1::parts::part_id,
        VolumeName::Gt3 => title_gt3::parts::part_id,
        VolumeName::Gt4 => title_gt4::parts::part_id,
        _ => title_gt2::parts::part_id,
    }
}

/// The installed catalog file of `dir` with `c` as its catalog.
fn catalog_with(dir: &Path, c: &Catalog) -> Result<Contents, String> {
    let d = encode_blocks(c).map_err(|e| format!("catalog: {}", e.0))?;
    with_record(&dir.join(CATALOG_FILE), &edition::key(CATALOG_ID, Kind::Catalog), Kind::Catalog, &d)
}

/// Takes edition `tag` out of the `volume` install under `root` (with `to`, in a copy made there): its own files, its lines
/// of the catalog and its disc in the installed cars' `found_on`. What is left says what the install said before it.
pub fn take_out(root: &Path, to: Option<&Path>, volume: VolumeName, tag: &str) -> Result<(), String> {
    let t = volume.dir();
    let dir = root.join(t);
    let ed = Edition::new(tag, tag).map_err(|e| e.0)?;
    let vol = Volume::open(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let cars = files_of(&dir, CARS)?;
    let own = items(&dir, &ed)?;
    let first = own.iter().flatten().next().ok_or_else(|| format!("no mod {tag} is installed: nothing changed"))?;
    let origin: Origin = edition::record(&vol, first, Kind::Origin).map_err(|e| e.0)?;
    let disc = origin.found_on.first().map(|f| f.disc.clone()).unwrap_or_default();
    if disc.is_empty() {
        return Err(format!("{first}: no disc in its origin: nothing changed"));
    }
    // (the game's own disc parts are never an edition's to remove)
    if installed(root, volume).is_some_and(|(stock, _)| stock == disc) {
        return Err(format!("{tag}: its origin names the game's own disc: nothing changed"));
    }
    let part_id = part_id_of(volume);
    let old = own_files(&dir, &ed, Some(&part_id(&disc, "")))?;
    let found = found_on(&vol, &cars, &ed, &[Some(&disc)], &|_, _| {})?;
    let mut c: Catalog = edition::record(&vol, CATALOG_ID, Kind::Catalog).map_err(|e| e.0)?;
    c.cars.retain(|l| !ed.holds(&l.id));
    c.courses.retain(|l| !ed.holds(&l.id));
    let catalog = catalog_with(&dir, &c)?;
    drop(vol);
    let ready = Ready { volume, built: Vec::new(), found, catalog, old, sum: Outcome::default(), tracks: 0 };
    write(ready, root, to, &ed)?;
    println!("I\t{t}\tedition {tag}\ttaken out: {} cars, {} courses", own[0].len(), own[1].len());
    Ok(())
}

/// Writes what [`gather`] made ready.
pub(crate) fn write(ready: Ready, root: &Path, to: Option<&Path>, ed: &Edition) -> Result<(), String> {
    let Ready {
        volume,
        built,
        found,
        catalog,
        mut old,
        sum,
        tracks,
    } = ready;
    let t = volume.dir();
    let mut anew: BTreeSet<String> = built.iter().chain(&found).map(|b| b.0.clone()).collect();
    anew.extend(old.iter().cloned());
    anew.insert(CATALOG_FILE.to_string());
    let root = target(root, to, volume, &anew)?;
    let inst = Installer::begin(
        root,
        volume,
        Writer::Install,
        &LockNote {
            whole: false,
            ids: vec![format!("{}{}", edition::MARK, ed.tag)],
        },
    )
    .map_err(|e| e.to_string())?;
    let mut size = 0;
    for (path, c) in &built {
        size += inst.put(path, c).map_err(|e| format!("{path}: {e}"))?;
        old.remove(path);
        println!("W\t{t}\t{path}\t{}", c.len());
    }
    for path in &old {
        inst.remove(path).map_err(|e| format!("{path}: {e}"))?;
        println!("R\t{t}\t{path}\tof the edition's earlier install");
    }
    for (path, c) in &found {
        inst.put(path, c).map_err(|e| format!("{path}: {e}"))?;
    }
    inst.put(CATALOG_FILE, &catalog).map_err(|e| format!("{CATALOG_FILE}: {e}"))?;
    inst.commit().map_err(|e| e.to_string())?;
    if sum.lines.is_empty() && sum.courses.is_empty() {
        return Ok(());
    }
    summary(t, &ed.tag, &sum, tracks);
    println!(
        "I\t{t}\tedition {}\t{} files of its own, {size} bytes\t{} engine sound sets\t{} installed cars also on this disc, {} of their origins written\t{} left out",
        ed.tag,
        built.len(),
        sum.sets,
        sum.also.len(),
        found.len(),
        sum.left_out.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests;
