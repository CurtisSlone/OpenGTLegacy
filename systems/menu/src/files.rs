//! Where the menu's files are, and loading them.
//!
//! The game's own files (the menu layout, the background, the title's logo) are in the `game` volume
//! ([`crate::own`]); the flags `--layout`, `--bg` and `--art` name others. What else is not given as a flag comes
//! from a cfg file next to the executable (`ui2d_root = ...`, `text = pixel|smooth`, and any number of
//! `ovol_root = ...`; relative paths from the executable's folder), else the defaults: the folder `ui2d` and the
//! folders of [`CONTENT`]. Installed content is looked up in `ui2d_root` and every OVol root: GT2's fonts (the
//! `gt2-ui2d` record; missing: the stand-in font) and the tiles' pictures (cars and courses of any title;
//! missing: no picture).

use std::io::Write;
use std::path::{Path, PathBuf};

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::ui2d::Ui2d;

use crate::{Res, draw, layout, log, pictures};

/// Where everything is.
#[derive(Clone, Debug)]
pub struct MenuFiles {
    /// The `game` volume: the game's own layout and pictures (`--game DIR`, else `content/game` next to the program).
    pub game: PathBuf,
    /// The layout, the background and the folder of the game's pictures, when flags name them.
    pub layout: Option<PathBuf>,
    pub background: Option<PathBuf>,
    pub art: Option<PathBuf>,
    pub ui2d_root: PathBuf,
    /// OVol roots holding installed title content (tile pictures; the Ui2d record too).
    pub ovol_roots: Vec<PathBuf>,
    pub text: draw::TextMode,
}

/// The game's names for its cache folder in the player's data ([`engine_ui::cache_dir`]): the menu's drawn pictures
/// and the window's built pipelines are kept there.
pub const CACHE: engine_ui::CacheNames<'static> = engine_ui::CacheNames {
    env: "GTL_CACHE_DIR",
    name: "GT Legacy",
    folder: "gt-legacy",
};

/// Sets `key = value` in the cfg file at `path`: the first line of that key (outside comments) replaced, the other
/// lines kept as they are, byte for byte; the line added at the end when the file has none (the file made when
/// missing). The new file is written beside the old one, then takes its place: a stop in between leaves the old one.
pub fn set_cfg(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let say = |e: std::io::Error| format!("{}: {e}", path.display());
    let old = match std::fs::read(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(say(e)),
    };
    let line = format!("{key} = {value}");
    let mut done = false;
    let mut text: Vec<u8> = Vec::with_capacity(old.len() + line.len() + 2);
    for l in old.split_inclusive(|b| *b == b'\n') {
        let t = String::from_utf8_lossy(l);
        let t = t.trim_start_matches('\u{feff}').trim();
        let same = !t.starts_with('#')
            && t.split_once('=')
                .is_some_and(|(k, _)| k.trim().replace('_', "-") == key.replace('_', "-"));
        if same && !done {
            text.extend_from_slice(line.as_bytes());
            text.extend_from_slice(if l.ends_with(b"\r\n") { b"\r\n" } else { b"\n" });
            done = true;
        } else {
            text.extend_from_slice(l);
        }
    }
    if !done {
        if text.last().is_some_and(|b| *b != b'\n') {
            text.push(b'\n');
        }
        text.extend_from_slice(line.as_bytes());
        text.push(b'\n');
    }
    // (a link stays a link: the file it names is replaced)
    let to = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = to.with_file_name(name);
    let write = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&text)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &to)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        say(e)
    })
}

/// The titles' volumes next to the program, GT2 first (what the installer makes; one that is missing is skipped).
pub const CONTENT: [&str; 4] = ["content/gt2", "content/gt1", "content/gt3", "content/gt4"];

/// The `game` volume next to the program.
pub const GAME: &str = "content/game";

impl MenuFiles {
    /// From the flags, then the cfg file `cfg_name` next to the executable, then the defaults.
    pub fn from_args(args: &[String], cfg_name: &str) -> MenuFiles {
        let dir = engine_ui::exe_dir();
        let cfg = engine_ui::Cfg::read(&dir.join(cfg_name));
        let smooth = args.iter().any(|a| a == "--smooth-text")
            || cfg.lines.iter().any(|(k, v)| k == "text" && v.eq_ignore_ascii_case("smooth"));
        let mut ovol_roots = cfg.paths(args, "--ovol-root", "ovol_root");
        if ovol_roots.is_empty() {
            ovol_roots = CONTENT.map(|c| dir.join(c)).to_vec();
        }
        let named = |f: &str| engine_ui::cfg::flag(args, f).map(PathBuf::from);
        MenuFiles {
            game: named("--game").unwrap_or_else(|| dir.join(GAME)),
            layout: named("--layout"),
            background: named("--bg"),
            art: named("--art"),
            ui2d_root: named("--ui2d-root")
                .or_else(|| cfg.lines.iter().find(|(k, _)| k == "ui2d_root").map(|(_, v)| dir.join(v)))
                .unwrap_or_else(|| dir.join("ui2d")),
            ovol_roots,
            text: if smooth {
                draw::TextMode::Smooth
            } else {
                draw::TextMode::Pixel
            },
        }
    }
}

/// What a run starts from: the layout and its text (a recording keeps it), the game's own pictures, the Ui2d record
/// (None: not installed) and the OVol roots that opened.
pub struct Loaded {
    pub layout: layout::Layout,
    pub text: String,
    pub own: crate::own::OwnArt,
    pub ui: Option<Ui2d>,
    pub roots: Vec<(PathBuf, std::sync::Arc<Ovol>)>,
}

/// The layout, the game's pictures and the installed content. Missing content is not an error (the menu runs with the
/// stand-in font and without pictures); a missing layout is.
pub fn load(p: &MenuFiles) -> Res<Loaded> {
    let (text, own) = crate::own::load(p)?;
    let l = layout::Layout::from_json(&text)?;
    log(&format!(
        "layout read: {} pages, {} palette colors",
        l.pages.len(),
        l.palette.len()
    ));
    let mut all = vec![p.ui2d_root.clone()];
    all.extend(p.ovol_roots.iter().cloned());
    let roots = pictures::open_roots(&all);
    let key = Key {
        id: l.ui2d.clone(),
        kind: Kind::Ui2d.tag(),
        sub: 0,
    };
    let mut ui = None;
    for (root, o) in &roots {
        match o.read_record::<Ui2d>(&key) {
            Some(Ok(u)) => {
                log(&format!("Ui2d record {} from {}", l.ui2d, root.display()));
                ui = Some(u);
                break;
            }
            Some(Err(e)) => log(&format!("Ui2d record {} in {}: {e}", l.ui2d, root.display())),
            None => {}
        }
    }
    if ui.is_none() {
        log(&format!(
            "no Ui2d record {} installed (a GT2 install with Ui2d holds it in gt2/ui2d.ovf)",
            l.ui2d
        ));
    }
    Ok(Loaded {
        layout: l,
        text,
        own,
        ui,
        roots,
    })
}

#[cfg(test)]
mod tests;
