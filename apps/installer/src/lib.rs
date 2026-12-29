//! The content installer: a player's disc images into OVol installs, and what goes in beside them.
//!
//! The whole installer is this library. Two programs hold it: `ovol-install` (scripts and tests) and the game,
//! which is the installer when its first argument is `install` (`game install all content gt2=...`, the same
//! arguments). Each disc of `all` is installed by the program started again, so [`main`] is told how that is
//! done ([`Program`]).
//!
//! # Modules
//!
//! * this file: the command line ([`main`]), one disc into one OVol folder, the generated part options;
//! * [`all`]: several titles into a content folder, each in a process of its own, and mods added to an installed
//!   title or taken out. The old install is kept until the new one is whole;
//! * `edition`: another disc's cars and courses beside the installed game's;
//! * [`folder`]: a mod folder or mod file exported, checked, packed and added;
//! * [`report`]: the lines a run writes for the program that started it, and their reader;
//! * [`host`]: the installer run by a host program as a process of its own;
//! * [`found`]: what is in the ROMS, MODS and content folders.
//!
//! The game uses [`host`], [`found`], [`report`], a few questions of [`all`] and [`folder`], and [`main`].
//!
//! # One disc
//!
//! A disc image is read in place and its title found by its game volume: GT2 (`GT2.VOL`), GT1 (its loose files:
//! `title_gt1::disc::is_gt1`), GT3 (`GT3.VOL`), GT4 (`GT4.VOL`). The title's own crate (`title_gt1` to
//! `title_gt4`) reads the disc; this crate writes the files of the title's volume in the OVol folder:
//!
//! * every file the disc holds as disc parts (an `Origin` and its `Source` entries, source entry `k` = input `k`);
//! * GT2: the volume's base records (`gt2-env`, `gt2-install`, the used-car lots `gt2-used-lots`, the shop
//!   wheels' pictures `gt2-wheels`) as `base.ovf`, the title's 2D art (`gt2-ui2d`) as `ui2d.ovf`, its menu art
//!   (`gt2-menu`) as `menu.ovf` and its classic data (`gt2-classic`, `gt2-classic-cars`, `gt2-classic-demos`) as
//!   `classic.ovf` (each course's classic block in its own file);
//! * each car and course whole (`title_gt2::install::whole`: its data records, its drawing records and its
//!   `Origin`) as `cars/<id>.ovf` and `courses/<id>.ovf` (a course with its map as a Ui2d record), then
//!   `catalog/catalog.ovf`. An item whose drawing does not build is left out;
//! * GT1, GT3 and GT4: each item whole in the same way, and their menu art (`gt1-menu`, `gt3-menu`, `gt4-menu`)
//!   as `menu.ovf` after the disc parts;
//! * each course's finished racing lines (`RaceLines`), made from its physics ([`course::race_lines`]).
//!
//! ```text
//! ovol-install <disc image (.cue, .bin, .iso)> <ovol folder> [threads N] [gt2 <GT2 ovol folder>]
//! ```
//!
//! The installers read the makers and the insert facts (`assets/insert/`) from the `game` volume
//! ([`ovol::io::game::decided`]). They find it as the game does: `GTL_GAME`, else `content/game` next to the
//! program. After the title, every install writes the shared `Makers` record into the `meta` volume (`defs.ovf`,
//! ID `makers`, with its `Origin`) from that volume, so every install writes the same record. A GT2 install also
//! writes GT2's part kinds there (`PartKinds`, ID `part-kinds`, with its `Origin`). The other entries of
//! `defs.ovf` are kept as stored.
//!
//! # Generated part options
//!
//! A GT1, GT3 or GT4 install writes each car's `tuning` (GT2's 50 shop items as part options) from the rule
//! measured on a GT2 install ([`find_gt2`]: the `gt2 <folder>` argument, `GTL_OVOL_GT2`, the OVol folder itself,
//! then the folders beside it, by name). The numbers are measured on that install at each run
//! (`part_rules::rule::from_install`); none are stored in the code. With no GT2 install found the installer says
//! so (an `N` line) and leaves `tuning` empty. A GT2 install then fills the other titles' cars in its own folder
//! ([`retune`]); `ovol-install tuning <ovol folder>` does the same for any folder, with no disc:
//!
//! ```text
//! ovol-install tuning <ovol folder> [gt2 <GT2 ovol folder>]
//! ```
//!
//! # Editions and mods
//!
//! Another disc's cars and courses (a mod, another region) go in beside the installed game's, under their own
//! IDs and a label; nothing the installed game reads changes ([`edition`]). `report` compares the disc's cars
//! and courses with the installed ones and writes nothing.
//!
//! ```text
//! ovol-install <disc image> <ovol folder> edition <tag> [label <text>] [as gt1|gt2|gt3|gt4] [report] [threads N]
//! ```
//!
//! But for GT2's, a disc's cars are added when they are new or look different, with `every` also those that
//! differ in their specs or sound alone (`title_disc::addon::wanted`). `to <folder>` leaves the install as it is
//! and makes a copy of it with the change. `remove` takes an edition out again; `mod` is how the game's Library
//! page does both ([`all::change`]):
//!
//! ```text
//! ovol-install remove <ovol folder> gt1|gt2|gt3|gt4 <tag> [to <folder>]
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 add <image> [label <text>] [threads N] [report] [watch]
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 remove <tag> [report] [watch]
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 export <content id> to <mod folder> [name <text>]
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 check <mod folder or .gtmod file>
//! ovol-install mod <content folder> gt1|gt2|gt3|gt4 pack <mod folder>
//! ```
//!
//! # Which title an image is
//!
//! The title is said, not found out. With `as <title>` the image is read as that title; what its extraction needs
//! and does not find is an error that names the file. Serial, volume ID and hash decide nothing: they are kept as
//! where the content came from. Without `as` the title is found by its volume, and a GT2 image that is not the
//! one installed needs `replace`.
//!
//! ```text
//! ovol-install <disc image> <ovol folder> as gt1|gt2|gt3|gt4 [threads N] [gt2 <GT2 ovol folder>]
//! ```
//!
//! # Several at once
//!
//! [`all`] installs each title into its own folder under a content folder.
//!
//! ```text
//! ovol-install all <content folder> gt2=<image> [gt1=<image>] [gt3=<image>] [gt4=<image>]
//!                  [threads N] [again] [report] [watch]
//! ```
//!
//! `report` writes lines for a program ([`report`]); with `watch` a run stops when its standard input closes.

pub mod all;
mod edition;
pub mod folder;
pub mod found;
pub mod host;
pub mod report;

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use course::race_lines;
use ovol::compression::store_many;
use ovol::format::codec::encode_blocks;
use ovol::format::sha256;
use ovol::insert::Decided;
use title_disc::image::Image;
use title_disc::disc::DiscFiles;
use ovol::io::lock::{InstallState, install_state};
use ovol::io::write::{Installer, Writer};
use ovol::models::container::entry::Stored;
use ovol::models::container::file::Contents;
use ovol::models::container::header::LEVEL_INSTALL;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::{LockNote, VolumeName};
use ovol::models::records::car::Car;
use ovol::models::records::meta::PartKinds;
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::tuning::Tuning;
use part_rules::measure::Effects;
use part_rules::rule::Rule;
use title_gt2::vol::{Gt2Disc, VOL};
use title_gt2::{install, parts};
use title_disc::addon::Which;

/// How the program that holds the installer is started as the installer: its file, and the words before the installer's
/// own arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub file: PathBuf,
    pub first: Vec<String>,
}

impl Program {
    /// The program running now.
    pub fn this(first: &[&str]) -> Result<Program, String> {
        let file = std::env::current_exe().map_err(|e| format!("where this program is: {e}"))?;
        Ok(Program { file, first: first.iter().map(|w| w.to_string()).collect() })
    }

    /// It as the installer; the installer's arguments go after.
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.file);
        c.args(&self.first);
        c
    }

    /// What to type for it.
    fn name(&self) -> String {
        let file = self.file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        [vec![file], self.first.clone()].concat().join(" ")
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

/// What the installers take from the `game` volume (the makers and the facts decided by hand).
fn decided() -> Result<Decided, String> {
    let dir = ovol::io::game::dir();
    ovol::io::game::decided(&dir).map_err(|e| {
        let var = ovol::io::game::DIR_VAR;
        format!("the game volume ({}): {e} (set {var} to the folder holding game.ovf files)", dir.display())
    })
}

fn gt2(
    img: &Image,
    root: &Path,
    threads: usize,
    kinds: &mut Option<(PartKinds, Origin)>,
    decided: &Decided,
) -> Result<(), String> {
    let gt2 = Gt2Disc::open(img).map_err(|e| e.0)?;
    let disc = parts::identity(&gt2).map_err(|e| e.0)?;
    *kinds = Some(install::part_kinds(&disc));
    println!("I\tgt2\t{disc}\t{} members", gt2.members.len());
    let inst = Installer::begin(
        root,
        VolumeName::Gt2,
        Writer::Install,
        &LockNote {
            whole: true,
            ids: Vec::new(),
        },
    )
    .map_err(|e| e.to_string())?;
    for part in parts::parts(&gt2) {
        let id = parts::part_id(&disc, &part);
        let files = parts::part_files(&gt2, img, &part).map_err(|e| format!("{part}: {}", e.0))?;
        let origin = Origin {
            made_by: vec![Step {
                tool: Tool {
                    name: parts::TOOL.into(),
                    version: Some(parts::VERSION),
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
        let o = encode_blocks(&origin).map_err(|e| format!("{part}: origin: {}", e.0))?;
        let mut datas: Vec<&[u8]> = vec![&o];
        datas.extend(files.iter().map(|(_, b)| b.as_slice()));
        let packed = store_many(&datas, LEVEL_INSTALL, threads).map_err(|e| format!("{part}: {e}"))?;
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
        let n = inst.put(&path, &c).map_err(|e| e.to_string())?;
        println!("W\tgt2\t{path}\t{}\t{n}", c.len());
    }
    let mut write = |item: install::Whole| -> Result<(), ovol::format::Error> {
        let path = item.path();
        let records = item.records()?;
        drop(item);
        let datas: Vec<&[u8]> = records.iter().map(|(_, _, _, d)| d.as_slice()).collect();
        let packed =
            store_many(&datas, LEVEL_INSTALL, threads).map_err(|e| ovol::format::Error(format!("{path}: {e}")))?;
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
        let n = inst
            .put(&path, &c)
            .map_err(|e| ovol::format::Error(format!("{path}: {e}")))?;
        println!("W\tgt2\t{path}\t{}\t{n}", c.len());
        Ok(())
    };
    let sum = install::whole(&gt2, &disc, decided, &mut write).map_err(|e| e.0)?;
    for n in &sum.notes {
        println!("N\tgt2\t{n}");
    }
    for n in &sum.left_out {
        println!("L\tgt2\t{n}");
    }
    println!(
        "I\tgt2\twhole\t{} cars ({} filled from the car database, {} race bodies, {} race versions, {} named, makers from {}, {} insertion entries; paints {} of {} named, {} cars with color chips)\t{} courses ({} with a map, {} with a classic block)\tui2d {}\tmenu art {}\tclassic tables {}, car rows {}, car models {}, license demos {}, rally ghosts {}, event records {}\tevents {}, licenses {}\tengine sound {} sets, {} banks, {} cars\tused lots {} ({} rows, {} cars)\tshop wheels {}\t{} left out\t{} notes",
        sum.cars,
        sum.cars_filled,
        sum.race_bodies,
        sum.race_versions,
        sum.cars_named,
        sum.makers_from
            .iter()
            .map(|(k, v)| format!("{k:?} {v}"))
            .collect::<Vec<_>>()
            .join(", "),
        sum.inserted,
        sum.paints_named,
        sum.paints,
        sum.cars_with_chips,
        sum.courses,
        sum.minimaps,
        sum.classic_courses,
        if sum.ui2d { "written" } else { "left out" },
        if sum.menu { "written" } else { "left out" },
        if sum.classic_tables { "written" } else { "left out" },
        sum.classic_cars,
        sum.classic_models,
        sum.classic_demos,
        sum.rally_ghosts,
        sum.classic_events,
        sum.events,
        sum.licenses,
        sum.sound_sets,
        sum.sound_banks,
        sum.cars_with_sound,
        sum.used_lots,
        sum.used_rows,
        sum.used_cars,
        sum.wheels,
        sum.left_out.len(),
        sum.notes.len()
    );
    inst.commit().map_err(|e| e.to_string())?;
    // a course left out makes the install an error (after the commit, for the `L` lines to be looked at), as GT1's,
    // GT3's and GT4's
    let lost: Vec<&String> = sum.left_out.iter().filter(|l| l.starts_with("course ")).collect();
    if !lost.is_empty() {
        return Err(format!(
            "gt2: {} course(s) failed to install (logged L): {}",
            lost.len(),
            lost.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("; ")
        ));
    }
    Ok(())
}

/// GT2's measured part effects and where they were measured.
struct Gt2Rule {
    effects: Effects,
    rules: Vec<Rule>,
    from: PathBuf,
}

impl Gt2Rule {
    fn tuning(&self, car: &Car) -> Option<Tuning> {
        part_rules::rule::tuning_for(car, &self.effects, &self.rules)
    }
}

/// The GT2 install the generated part options are measured on: the `gt2 <folder>` argument (`given`; an error
/// when it cannot be used), else `GTL_OVOL_GT2`, else `root` itself (a folder that holds every title), else the
/// folders beside `root` in name order (one folder a title). The first that holds GT2's classic car rows. Read
/// only. `Ok(Err(looked))`: none found, with the folders looked in.
fn find_gt2(root: &Path, given: Option<&Path>) -> Result<Result<Gt2Rule, Vec<PathBuf>>, String> {
    let measure = |dir: &Path| -> Result<Gt2Rule, String> {
        let o = ovol::io::Ovol::open(dir).map_err(|e| e.to_string())?;
        let (effects, rules) = part_rules::rule::from_install(&o)?;
        Ok(Gt2Rule {
            effects,
            rules,
            from: dir.to_path_buf(),
        })
    };
    if let Some(dir) = given {
        return measure(dir)
            .map(Ok)
            .map_err(|e| format!("gt2 {}: not a usable GT2 install: {e}", dir.display()));
    }
    let mut look: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("GTL_OVOL_GT2").filter(|v| !v.is_empty()) {
        look.push(PathBuf::from(dir));
    }
    look.push(root.to_path_buf());
    if let Some(parent) = root.parent().filter(|p| !p.as_os_str().is_empty()) {
        let mut beside: Vec<PathBuf> = std::fs::read_dir(parent)
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        beside.sort();
        look.extend(beside.into_iter().filter(|p| p != root && p.is_dir()));
    }
    for dir in &look {
        if dir.join(VolumeName::Gt2.dir()).is_dir()
            && let Ok(r) = measure(dir)
        {
            return Ok(Ok(r));
        }
    }
    Ok(Err(look))
}

/// The line that says where the options come from, or that there are none.
fn tuning_line(title: &str, rule: &Result<Gt2Rule, Vec<PathBuf>>, program: &Program) {
    match rule {
        Ok(r) => println!(
            "I\t{title}\ttuning\tGT2's part effects measured on {} ({} cars, {} of {} shop items with operations): each car gets its generated part options",
            r.from.display(),
            r.effects.cars,
            r.rules.iter().filter(|x| !x.ops.is_empty()).count(),
            r.rules.len()
        ),
        Err(looked) => println!(
            "N\t{title}\ttuning\tno GT2 install found: the cars' tuning is left empty (no part options). Install GT2 into this folder, or run `{} tuning <this folder> gt2 <GT2 ovol folder>`, and it is filled in. Looked in: {}",
            program.name(),
            looked
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// The car data tool and version each title's installer writes today (a car's `Origin` names them).
fn data_tool(v: VolumeName) -> Option<(&'static str, u32)> {
    match v {
        VolumeName::Gt1 => Some((title_gt1::cars::TOOL, title_gt1::cars::VERSION)),
        VolumeName::Gt3 => Some((title_gt3::install::DATA_TOOL, title_gt3::install::DATA_VERSION)),
        VolumeName::Gt4 => Some((title_gt4::data::TOOL, title_gt4::data::VERSION)),
        _ => None,
    }
}

/// Fills in the generated part options of the GT1, GT3 and GT4 cars already installed in `root` (a GT2 install
/// that came after them, or `ovol-install tuning`): each car file whose `tuning` differs from what `rule` gives
/// is written again with only its car record changed (the other entries as stored), in one partial install a
/// volume. A volume installed by an older installer (its cars' `Origin` names another data version) is left
/// alone and named: it needs its own disc again. The bytes are the ones a fresh install with the same GT2
/// install present writes.
fn retune(root: &Path, rule: &Gt2Rule, threads: usize) -> Result<(), String> {
    use ovol::io::read::{ContentFile, Volume};
    for name in [VolumeName::Gt1, VolumeName::Gt3, VolumeName::Gt4] {
        let dir = root.join(name.dir());
        let title = name.dir();
        if !dir.join("cars").is_dir() {
            continue;
        }
        let Some((tool, version)) = data_tool(name) else {
            continue;
        };
        let vol = Volume::open(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("cars"))
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "ovf"))
            .collect();
        files.sort();
        // (file name, the file's contents with the new car record)
        let mut changed: Vec<(String, String, Contents)> = Vec::new();
        let (mut same, mut old) = (0usize, 0usize);
        for path in &files {
            let f = ContentFile::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let Some(entry) = f.info.entries.iter().find(|e| e.key.kind == Kind::Car.tag()) else {
                continue;
            };
            let key = entry.key.clone();
            let origin_key = Key {
                id: key.id.clone(),
                kind: Kind::Origin.tag(),
                sub: 0,
            };
            let current = vol
                .read_record::<Origin>(&origin_key)
                .and_then(|o| o.ok())
                .is_some_and(|o| {
                    o.made_by
                        .iter()
                        .any(|s| s.tool.name == tool && s.tool.version == Some(version))
                });
            if !current {
                old += 1;
                continue;
            }
            let mut car: Car = vol
                .read_record(&key)
                .ok_or_else(|| format!("{}: no car record", key.id))?
                .map_err(|e| format!("{}: {e}", key.id))?;
            let tuning = rule.tuning(&car);
            if car.tuning == tuning {
                same += 1;
                continue;
            }
            car.tuning = tuning;
            let d = encode_blocks(&car).map_err(|e| format!("{}: car: {}", key.id, e.0))?;
            let packed = store_many(&[d.as_slice()], LEVEL_INSTALL, threads).map_err(|e| format!("{}: {e}", key.id))?;
            let mut c = Contents::new();
            for e in f.info.entries.iter().filter(|e| e.key != key) {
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
            for bytes in packed {
                c.insert(key.clone(), stored(Kind::Car, &d, bytes));
            }
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            changed.push((format!("cars/{file}"), key.id.clone(), c));
        }
        drop(vol);
        if old > 0 {
            println!(
                "N\t{title}\ttuning\t{old} cars were installed by another version of the installer (not {tool} {version}): left as they are; install {title} again from its disc to get the part options"
            );
        }
        if changed.is_empty() {
            println!(
                "I\t{title}\ttuning\t{same} cars already hold the options this GT2 install gives; nothing written"
            );
            continue;
        }
        let inst = Installer::begin(
            root,
            name,
            Writer::Install,
            &LockNote {
                whole: false,
                ids: changed.iter().map(|c| c.1.clone()).collect(),
            },
        )
        .map_err(|e| format!("{title}: {e}"))?;
        for (path, _, c) in &changed {
            inst.put(path, c).map_err(|e| format!("{title}: {path}: {e}"))?;
        }
        inst.commit().map_err(|e| format!("{title}: {e}"))?;
        println!(
            "W\t{title}\ttuning\t{} car files written again with their part options (GT2's part effects measured on {}), {same} unchanged",
            changed.len(),
            rule.from.display()
        );
    }
    Ok(())
}

/// Writes the `Makers` record and its `Origin` into `root`'s `meta` volume (`defs.ovf`), from the `game` volume,
/// and with `kinds` (a GT2 install, item version 12) the `PartKinds` record and its `Origin`. Only those IDs
/// change: every other entry `defs.ovf` already holds (field definitions, part kinds of another install) is copied
/// over as stored (the volume is not owned whole).
fn makers(root: &Path, kinds: Option<(PartKinds, Origin)>, decided: &Decided) -> Result<(), String> {
    use ovol::io::read::ContentFile;
    use ovol::models::records::meta::{DEFS_FILE, MAKERS_ID, PART_KINDS_ID};
    let (m, origin) = (&decided.makers, &decided.makers_origin);
    let d = encode_blocks(m).map_err(|e| format!("makers: {}", e.0))?;
    let o = encode_blocks(origin).map_err(|e| format!("makers: origin: {}", e.0))?;
    let mut records = vec![(MAKERS_ID, Kind::Makers, d), (MAKERS_ID, Kind::Origin, o)];
    if let Some((k, ko)) = &kinds {
        records.push((
            PART_KINDS_ID,
            Kind::PartKinds,
            encode_blocks(k).map_err(|e| format!("part kinds: {}", e.0))?,
        ));
        records.push((
            PART_KINDS_ID,
            Kind::Origin,
            encode_blocks(ko).map_err(|e| format!("part kinds: origin: {}", e.0))?,
        ));
    }
    let ids: Vec<&str> = records.iter().map(|r| r.0).collect();
    let datas: Vec<&[u8]> = records.iter().map(|r| r.2.as_slice()).collect();
    let packed = store_many(&datas, LEVEL_INSTALL, 1).map_err(|e| format!("meta: {e}"))?;
    let mut lock_ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    lock_ids.dedup();
    let inst = Installer::begin(
        root,
        VolumeName::Meta,
        Writer::Install,
        &LockNote {
            whole: false,
            ids: lock_ids,
        },
    )
    .map_err(|e| format!("meta: {e}"))?;
    let mut c = Contents::new();
    let old = root.join(VolumeName::Meta.dir()).join(DEFS_FILE);
    let mut kept = 0;
    if old.is_file() {
        let f = ContentFile::open(&old).map_err(|e| format!("{}: {e}", old.display()))?;
        for e in f.info.entries.iter().filter(|e| !ids.contains(&e.key.id.as_str())) {
            let bytes = f
                .read(e)
                .map_err(|err| format!("{}: {}: {err}", old.display(), e.key.id))?;
            c.insert(
                e.key.clone(),
                Stored {
                    kind_version: e.kind_version,
                    bytes,
                    unpacked: e.unpacked,
                    sha_unpacked: e.sha_unpacked,
                },
            );
            kept += 1;
        }
    }
    for ((id, kind, data), bytes) in records.iter().zip(packed) {
        c.insert(
            Key {
                id: (*id).into(),
                kind: kind.tag(),
                sub: 0,
            },
            stored(*kind, data, bytes),
        );
    }
    let n = inst.put(DEFS_FILE, &c).map_err(|e| format!("meta/{DEFS_FILE}: {e}"))?;
    inst.commit().map_err(|e| format!("meta: {e}"))?;
    println!(
        "W\tmeta\t{DEFS_FILE}\t{} makers (game), {} part kinds, {kept} other entries kept\t{n}",
        m.makers.len(),
        kinds.as_ref().map_or(0, |k| k.0.kinds.len())
    );
    Ok(())
}

/// The value after `name` among the trailing arguments (`threads 2 gt2 DIR`).
fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].as_str())
}

/// The `gt2 <folder>` argument (not the title of `as gt2`).
fn gt2_folder(args: &[String]) -> Option<&str> {
    let at = (0..args.len()).find(|&k| args[k] == "gt2" && (k == 0 || args[k - 1] != "as"))?;
    args.get(at + 1).map(String::as_str)
}

/// A GT1, GT3 or GT4 install, given what writes each car's `tuning`.
type TitleInstall<'a> = dyn FnMut(&dyn Fn(&Car) -> Option<Tuning>) -> Result<(), String> + 'a;

const USAGE: &str = "usage: ovol-install all <content folder> gt2=<image> [gt1=<image>] [gt3=<image>] [gt4=<image>] [threads N] [again] [report] [watch]
       ovol-install <disc image> <ovol folder> as gt1|gt2|gt3|gt4 [threads N] [gt2 <GT2 ovol folder>]
       ovol-install <disc image> <ovol folder> [threads N] [gt2 <GT2 ovol folder>]
       ovol-install tuning <ovol folder> [threads N] [gt2 <GT2 ovol folder>]
       ovol-install <disc image> <ovol folder> edition <tag> [label <text>] [as gt1|gt2|gt3|gt4] [every] [report] [threads N] [to <new folder>]
       ovol-install remove <ovol folder> gt1|gt2|gt3|gt4 <tag> [to <new folder>]
       ovol-install mod <content folder> gt1|gt2|gt3|gt4 add <image> [label <text>] [threads N] [report] [watch]
       ovol-install mod <content folder> gt1|gt2|gt3|gt4 remove <tag> [report] [watch]
       ovol-install mod <content folder> gt1|gt2|gt3|gt4 export <content id> to <mod folder> [name <text>]
       ovol-install mod <content folder> gt1|gt2|gt3|gt4 check <mod folder or .gtmod file>
       ovol-install mod <content folder> gt1|gt2|gt3|gt4 pack <mod folder>
       ovol-install <GT2 disc image> <ovol folder> replace [threads N]";

/// What the extraction of title `t` cannot do without: an error naming the first file that is not there. It looks for
/// files, nothing in them.
fn needs(t: &str, img: &Image) -> Result<(), String> {
    let there = |names: &[&str]| match names.iter().find(|n| !img.files.contains_key(**n)) {
        Some(n) => Err(format!("{n}: {MISSING}")),
        None => Ok(()),
    };
    match t {
        "gt1" => there(&title_gt1::disc::FILES),
        "gt3" => there(&[title_gt3::vol::VOL]),
        "gt4" => there(&title_gt4::vol::VOLS[..1]),
        _ => {
            there(&[VOL, title_gt2::ui2d::OVL])?;
            let gt2 = Gt2Disc::open(img).map_err(|e| e.0)?;
            // (the license demos too: every race of the game's own starts from their records)
            let demo = title_gt2::classic::demo_files();
            for f in [title_gt2::rows::CARDB, "crstim.arc"].into_iter().chain(demo.first().map(String::as_str)) {
                if gt2.size(f).or_else(|| gt2.size(&format!("{f}.gz"))).is_none() {
                    return Err(format!("{f}: {MISSING}"));
                }
            }
            title_gt2::program::read(&gt2).map(|_| ()).map_err(|e| e.0)
        }
    }
}

/// How the titles' readers say that a file is not there.
const MISSING: &str = "not in this image";

/// An extraction's error for the player: the title's files are not there, or what went wrong.
fn plain(t: &str, e: &str) -> String {
    match e.strip_suffix(MISSING).and_then(|f| f.strip_suffix(": ")) {
        Some(f) => {
            let f = f.rsplit(": ").next().unwrap_or(f);
            format!("{}'s files are not in this image ({f} is missing)", all::full_name(t))
        }
        None => format!("The extraction did not work: {e}"),
    }
}

/// Whether the volume of title `t` in `root` was finished and has cars and courses in it.
fn has_content(root: &Path, t: &str) -> bool {
    let dir = root.join(t);
    let some = |d: &str| std::fs::read_dir(dir.join(d)).is_ok_and(|mut r| r.next().is_some());
    matches!(install_state(&dir), Ok(InstallState::Idle)) && some("cars") && some("courses")
}

/// A panic's message.
fn panicked(e: &(dyn std::any::Any + Send)) -> String {
    let text = e.downcast_ref::<String>().map(String::as_str).or(e.downcast_ref::<&str>().copied());
    format!("a file in it is not laid out as expected ({})", text.unwrap_or("no reason given"))
}

/// Before a whole GT2 install: an error when another disc's GT2 is installed and `replace` was not given, and a line
/// for each edition the install takes out (it writes the volume whole).
fn before_gt2(img: &Image, root: &Path, rest: &[String], program: &Program) -> Result<(), String> {
    let Some((had, editions)) = edition::installed(root, VolumeName::Gt2) else {
        return Ok(());
    };
    let disc = parts::identity(&Gt2Disc::open(img).map_err(|e| e.0)?).map_err(|e| e.0)?;
    if had != disc && !rest.iter().any(|a| a == "replace") {
        return Err(format!(
            "GT2 is already installed from another disc ({had}; this one is {disc}): nothing changed. To install this one, delete the folder {} first. (To add this disc's own cars beside it: {} <disc> <that folder> edition <tag> label <text>. To put this disc's game in its place: the same with `replace`)",
            root.display(),
            program.name()
        ));
    }
    for (tag, label) in editions {
        println!(
            "N\tgt2\tthe cars of edition {tag} ({label}) are taken out by this install: add them again after it with {} <their disc> {} edition {tag} label \"{label}\"",
            program.name(),
            root.display()
        );
    }
    Ok(())
}

/// The installer with `args` (without the program and [`Program::first`]). What it says goes to standard output and error.
pub fn main(args: &[String], program: &Program) -> ExitCode {
    let (Some(image), Some(root)) = (args.first(), args.get(1)) else {
        eprintln!("{}", USAGE.replace("ovol-install", &program.name()));
        return ExitCode::from(2);
    };
    let rest = args.get(2..).unwrap_or_default();
    let threads = option(rest, "threads").and_then(|n| n.parse().ok()).unwrap_or(2);
    let word = |w: &str| rest.iter().any(|a| a == w);
    if image == "all" || image == "mod" {
        if image == "mod"
            && let Some(r) = folder::command(Path::new(root), rest)
        {
            return match r {
                Ok(line) => {
                    println!("{line}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    println!("{e}");
                    ExitCode::FAILURE
                }
            };
        }
        let how = all::Run {
            threads,
            say: if word("report") { all::Say::Lines } else { all::Say::Person },
            watch: word("watch"),
            again: word("again"),
        };
        let r = match image.as_str() {
            "all" => all::run(Path::new(root), &all::picks(rest), how, program),
            _ => all::Change::of(rest).and_then(|c| all::change(Path::new(root), &c, how, program)),
        };
        match &r {
            _ if word("report") => report::end_line(&r),
            Err(e) => println!("\n{e}"),
            Ok(()) => {}
        }
        return if r.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    if word("watch")
        && let Err(e) = all::when_closed(|| std::process::exit(all::STOPPED))
    {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    let given = gt2_folder(rest).map(Path::new);
    let root = Path::new(root);
    let to = option(rest, "to").map(Path::new);
    if image == "remove" {
        let volume = rest.first().and_then(|t| all::with_mods(t)).ok_or("gt1, gt2, gt3 or gt4 is expected".to_string());
        let tag = rest.get(1).map(String::as_str).unwrap_or_default();
        return match volume.and_then(|v| edition::take_out(root, to, v, tag)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if image == "tuning" {
        let r = find_gt2(root, given).and_then(|rule| match rule {
            Ok(rule) => retune(root, &rule, threads),
            Err(looked) => Err(format!(
                "no GT2 install found (looked in: {}): nothing changed",
                looked
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        });
        return match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    // a mod folder: its changed cars beside the installed game's, named by its mod.txt
    if Path::new(image).is_dir() || folder::is_pack(Path::new(image)) {
        let volume = option(rest, "as").and_then(all::with_mods).ok_or("as gt1, gt2, gt3 or gt4 is expected".to_string());
        let r = volume.and_then(|v| {
            let build = || {
                let decided = decided()?;
                folder::add(Path::new(image), v, (root, to), (threads, &decided), word("report"))
            };
            catch_unwind(AssertUnwindSafe(build)).unwrap_or_else(|e| Err(panicked(&*e)))
        });
        return match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let img = match Image::open(Path::new(image)) {
        Ok(i) => i,
        Err(e) => {
            match option(rest, "as") {
                Some(_) => {
                    let e = e.to_string();
                    let why = e.strip_prefix("not a disc image: ").unwrap_or(&e);
                    eprintln!("This file could not be read as a disc image: {why}");
                }
                None => eprintln!("{image}: {e}"),
            }
            return ExitCode::FAILURE;
        }
    };
    // which title: said, else (the game's scripts) found by the image's volume
    let said = option(rest, "as");
    let title = match said {
        Some(t) => all::TITLES.iter().map(|x| x.0).find(|x| *x == t),
        None if img.files.contains_key(VOL) => Some("gt2"),
        None if img.files.contains_key(title_gt3::vol::VOL) => Some("gt3"),
        None if title_gt4::install::is_gt4(&img) => Some("gt4"),
        None if title_gt1::disc::is_gt1(&img) => Some("gt1"),
        None => None,
    };
    let Some(title) = title else {
        match said {
            Some(t) => eprintln!("as {t}: a title is gt1, gt2, gt3 or gt4"),
            None => eprintln!("{image}: no title's files found (GT2.VOL, GT3.VOL, GT4.VOL, or GT1's own): say it with `as <title>`"),
        }
        return ExitCode::FAILURE;
    };
    let decided = match decided() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(tag) = option(rest, "edition") {
        let rule = match find_gt2(root, given) {
            Ok(r) => r.ok(),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        };
        let tune = |car: &Car| rule.as_ref().and_then(|r| r.tuning(car));
        let r = title_disc::edition::Edition::new(tag, option(rest, "label").unwrap_or(tag))
            .map_err(|e| e.0)
            .and_then(|ed| {
                let which = if word("every") { Which::Every } else { Which::default() };
                let volume = all::with_mods(title).ok_or_else(|| format!("{title}: no mods for this title"))?;
                let dry = word("report");
                let how = edition::How { ed: &ed, which, tune: &tune, threads, dry, decided: &decided };
                let build = || edition::run(&img, volume, (root, to), &how);
                // (a file of any kind may be given, as for a whole install)
                let r = catch_unwind(AssertUnwindSafe(build)).unwrap_or_else(|e| Err(panicked(&*e)));
                r.map_err(|e| if e.ends_with(MISSING) { plain(title, &e) } else { e })
            });
        return match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let mut kinds = None;
    // the generated part options of a GT1, GT3 or GT4 install: measured on the GT2 install found, once
    let other = |title: &str, run: &mut TitleInstall<'_>| -> Result<(), String> {
        let rule = find_gt2(root, given)?;
        tuning_line(title, &rule, program);
        let (with, without) = (Cell::new(0usize), Cell::new(0usize));
        let tune = |car: &Car| -> Option<Tuning> {
            let t = rule.as_ref().ok().and_then(|r| r.tuning(car));
            let n = if t.is_some() { &with } else { &without };
            n.set(n.get() + 1);
            t
        };
        let r = run(&tune);
        println!(
            "I\t{title}\ttuning\t{} cars with part options, {} without{}",
            with.get(),
            without.get(),
            if rule.is_ok() && without.get() > 0 {
                " (no mass or engine curve of their own)"
            } else {
                ""
            }
        );
        r
    };
    let mut extract = || match title {
        "gt2" => before_gt2(&img, root, rest, program)
            .and_then(|()| gt2(&img, root, threads, &mut kinds, &decided))
            .and_then(|()| {
            // the other titles already in this folder get their part options from this install
            let others = [VolumeName::Gt1, VolumeName::Gt3, VolumeName::Gt4]
                .iter()
                .any(|v| root.join(v.dir()).join("cars").is_dir());
            match find_gt2(root, Some(root)) {
                _ if !others => Ok(()),
                Ok(Ok(rule)) => retune(root, &rule, threads),
                Ok(Err(_)) => Ok(()),
                Err(e) => Err(e),
            }
        }),
        "gt3" => other("gt3", &mut |tune| {
            let with = (tune, &race_lines::make as _, &decided);
            title_gt3::install::install(&img, root, threads, with, &mut |l| println!("{l}"))
        }),
        "gt4" => other("gt4", &mut |tune| {
            let log = &mut |l| println!("{l}");
            let with = (tune, &race_lines::make as _, &decided);
            title_gt4::install::run(&img, root, threads, with, log).map_err(|e| e.0)
        }),
        _ => other("gt1", &mut |tune| {
            title_gt1::install::run(&img, root, threads, (tune, &race_lines::make), &decided).map_err(|e| e.0)
        }),
    };
    if said.is_some() {
        // (a file of any kind may be given: what a reader does not expect ends as this title's error, not as a crash)
        let r = catch_unwind(AssertUnwindSafe(|| needs(title, &img).and_then(|()| extract())))
            .unwrap_or_else(|e| Err(panicked(&*e)));
        let partly = match r {
            Ok(()) if !has_content(root, title) => Err("no cars or no courses could be read from it".to_string()),
            Ok(()) => Ok(None),
            // (the titles finish their volume before they tell which courses they could not make)
            Err(e) if has_content(root, title) => Ok(Some(e)),
            Err(e) => Err(e),
        };
        return match partly.and_then(|p| makers(root, kinds, &decided).map(|()| p)) {
            Ok(None) => ExitCode::SUCCESS,
            Ok(Some(e)) => {
                eprintln!("{e}");
                ExitCode::from(all::PARTLY as u8)
            }
            Err(e) => {
                eprintln!("{}", plain(title, &e));
                ExitCode::FAILURE
            }
        };
    }
    let r = extract();
    match r.and_then(|()| makers(root, kinds, &decided)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
