//! What is in the player's folders: the disc images of the ROMS folder, the mods of the MODS folder next to it,
//! and the titles and mods installed in the content folder.
//!
//! * [`look`] reads all three once. It also throws away what a failed or stopped install left ([`all::tidy`]).
//! * [`Watch`] tells when the ROMS folder's files have changed and then been still (a disc may still be copying).
//! * [`make_mods_dir`] makes the MODS folder with its `README.txt`.
//!
//! What is in a file is not looked at here, but a `.cue` sheet for the files it names.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::all::{self, How, TITLES};
use crate::folder;

/// The name of the folder of the player's own mods, next to the ROMS folder.
pub const MODS: &str = "MODS";

/// What that folder's `README.txt` says.
const README: &str = "MODS: your own mods, one folder each, and mod files (.gtmod) from others.\n\n\
1. In the game: drive a car in Arcade Mode, then Library, Mods, Export car. A folder appears here.\n\
   Export track does the same for the course of that race.\n\
2. Change its files: specs.txt (the numbers), paints.txt (names and colors), the pictures in textures.\n\
   A track: track.txt (names, light, sky) and the pictures in textures. Its road stays as it is.\n\
3. Library, Mods: choose the folder on Mod file, then Check mod. check.txt in the folder lists what to fix.\n\
4. Install mod adds your car or track to the game beside the original. Remove mod takes it out.\n\
5. Share mod writes <tag>.gtmod here: your changes only, the file to give to others. Pictures keep their size.\n\
6. A .gtmod from someone else: put it here, choose it on Mod file, then Install mod. It needs the same game.\n\n\
A folder holds content of your disc: hand on the .gtmod, never the folder.\n";

/// The most mod folders and mod files of the MODS folder that are listed.
const MOST_MODS: usize = 200;

/// The MODS folder that belongs to the ROMS folder `roms`.
pub fn mods_dir(roms: &Path) -> PathBuf {
    roms.with_file_name(MODS)
}

/// Makes the MODS folder `dir`, and its `README.txt` when that is not there.
pub fn make_mods_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let readme = dir.join("README.txt");
    if readme.exists() { Ok(()) } else { std::fs::write(readme, README) }
}

/// Whether a car or course of content ID `id` can be exported into a folder of that name: an ID is lowercase
/// letters, digits, `-`, `_` and `~`, and anything else is not a folder's name.
pub fn exportable(id: &str) -> bool {
    let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' || c == '~';
    !id.is_empty() && id.chars().all(ok)
}

/// `paths` by file name whatever its case, then by path.
fn by_name(paths: &mut [PathBuf]) {
    paths.sort_by_key(|p| (p.file_name().map(|n| n.to_string_lossy().to_lowercase()), p.clone()));
}

/// The folders of `dir` that are mods (each has a `mod.txt` of its own) and the mod files in it (`.gtmod`), by
/// name, at most [`MOST_MODS`]; a link is not followed.
pub fn mod_folders(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let is = |p: &PathBuf| {
        let real = |f: &Path| std::fs::symlink_metadata(f).ok();
        let folder = real(p).is_some_and(|m| m.is_dir()) && real(&p.join("mod.txt")).is_some_and(|m| m.is_file());
        folder || (folder::is_pack(p) && real(p).is_some_and(|m| m.is_file()))
    };
    let mut v: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).filter(is).collect();
    by_name(&mut v);
    v.truncate(MOST_MODS);
    v
}

/// The files of a folder and of the folders in it: path, size and time, sorted.
pub type Listing = Vec<(PathBuf, u64, Option<SystemTime>)>;

/// The [`Listing`] of `dir`. A link to a folder is looked into as the folder is.
pub fn listing(dir: &Path) -> Listing {
    let files = |d: &Path| -> Vec<std::fs::DirEntry> {
        std::fs::read_dir(d).map(|r| r.flatten().collect()).unwrap_or_default()
    };
    let mut v = Vec::new();
    let mut add = |p: PathBuf, m: &std::fs::Metadata| v.push((p, m.len(), m.modified().ok()));
    for e in files(dir) {
        let Ok(m) = std::fs::metadata(e.path()) else { continue };
        if m.is_dir() {
            for f in files(&e.path()) {
                if let Some(m) = std::fs::metadata(f.path()).ok().filter(|m| m.is_file()) {
                    add(f.path(), &m);
                }
            }
        } else {
            add(e.path(), &m);
        }
    }
    v.sort();
    v
}

/// A folder's files as last looked at, and what has changed since.
#[derive(Debug, Default)]
pub struct Watch {
    seen: Option<Listing>,
    changed: Option<(Listing, Instant)>,
}

impl Watch {
    /// Takes the files of `dir` as they are now for seen.
    pub fn look(&mut self, dir: &Path) {
        self.seen = Some(listing(dir));
        self.changed = None;
    }

    /// Whether the files of `dir` are other than the seen ones and have been the same for `still`. To be asked now
    /// and then; [`Watch::look`] takes the new files for seen.
    pub fn changed(&mut self, dir: &Path, still: Duration) -> bool {
        let now = listing(dir);
        if self.seen.as_ref() == Some(&now) {
            self.changed = None;
            return false;
        }
        match &self.changed {
            Some((l, since)) if *l == now => since.elapsed() >= still,
            _ => {
                self.changed = Some((now, Instant::now()));
                false
            }
        }
    }
}

/// What [`look`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The disc images of the ROMS folder, by name.
    pub images: Vec<PathBuf>,
    /// Why the ROMS folder could not be read (then `images` is empty).
    pub unread: Option<String>,
    /// How each title of [`TITLES`] is installed.
    pub titles: [How; 4],
    /// The mods installed in each title of [`TITLES`]: tag and label.
    pub mods: [Vec<(String, String)>; 4],
    /// The mod folders and mod files of the MODS folder, by name.
    pub folders: Vec<PathBuf>,
}

/// What is in the ROMS folder `roms`, its MODS folder and the content folder `content` now.
pub fn look(roms: &Path, content: &Path) -> Found {
    all::tidy(content);
    let (mut images, unread) = match all::images(roms) {
        Ok(v) => (v, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    by_name(&mut images);
    let titles = TITLES.map(|t| all::state(content, t.0));
    let folders = mod_folders(&mods_dir(roms));
    let mods = std::array::from_fn(|t| match titles[t] {
        How::Missing => Vec::new(),
        _ => all::mods(content, TITLES[t].0),
    });
    Found { images, unread, titles, mods, folders }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_that_are_folder_names() {
        assert!(exportable("gt4-niss0034") && exportable("gt2-a_b~1"));
        assert!(!exportable("") && !exportable("../out") && !exportable("Gt4") && !exportable("a b"));
    }

    #[test]
    fn changed_files_are_told_once_still() {
        let d = std::env::temp_dir().join(format!("gtl-found-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("ROMS/x")).unwrap();
        let roms = d.join("ROMS");
        let mut w = Watch::default();
        w.look(&roms);
        assert!(!w.changed(&roms, Duration::ZERO));
        std::fs::write(roms.join("x/a.iso"), "a").unwrap();
        // first seen to differ, then still
        assert!(!w.changed(&roms, Duration::ZERO) && w.changed(&roms, Duration::ZERO));
        assert!(!w.changed(&roms, Duration::from_secs(3600)));
        w.look(&roms);
        assert!(!w.changed(&roms, Duration::ZERO));
        // the MODS folder: a folder with a mod.txt is a mod, another is none
        let mods = mods_dir(&roms);
        make_mods_dir(&mods).unwrap();
        std::fs::create_dir_all(mods.join("mine")).unwrap();
        std::fs::create_dir_all(mods.join("notes")).unwrap();
        std::fs::write(mods.join("mine/mod.txt"), "").unwrap();
        assert!(mods.join("README.txt").is_file());
        let found = look(&roms, &d.join("content"));
        assert_eq!((found.images, found.folders), (vec![roms.join("x/a.iso")], vec![mods.join("mine")]));
        assert!(found.unread.is_none() && found.titles.iter().all(|t| *t == How::Missing));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
