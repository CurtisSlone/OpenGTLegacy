//! The game's own files: the menu layout, the background and the title's logo. They are in the `game` volume
//! (`content/game` next to the program, [`ovol::io::game`]), made when the program is staged. A flag names another
//! file for a test or a developer's run (`--layout`, `--bg`, `--art DIR`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use engine_render::Image;
use ovol::io::game::{self, GameFiles};
use ovol::models::records::texture::Pixels;

use crate::Res;
use crate::files::MenuFiles;

/// A PNG file as a picture (RGBA rows).
fn read_png(path: &Path) -> Res<Image> {
    let (width, height, rgba) = engine_ui::shot::load_png(path)?;
    Ok(Image { width, height, rgba })
}

/// Where the game's own pictures come from: the files the flags name, then the `game` volume's, then those beside the
/// layout a flag names.
#[derive(Debug, Default)]
pub struct OwnArt {
    background: Option<PathBuf>,
    dir: Option<PathBuf>,
    volume: BTreeMap<String, Image>,
    beside: Option<PathBuf>,
}

impl OwnArt {
    /// The picture the layout calls `name` (`title-logo.png`; the volume's piece has the name without the ending).
    pub fn picture(&self, name: &str) -> Res<Image> {
        if let Some(p) = self.dir.as_ref().map(|d| d.join(name)).filter(|p| p.exists()) {
            return read_png(&p);
        }
        if let Some(i) = self.volume.get(name.strip_suffix(".png").unwrap_or(name)) {
            return Ok(i.clone());
        }
        match self.beside.as_ref().or(self.dir.as_ref()) {
            Some(d) => read_png(&d.join(name)),
            None => Err("not in the game volume".into()),
        }
    }

    /// The menu's background, `name` in the layout. Asked for once: the volume's picture is given away.
    pub fn take_background(&mut self, name: &str) -> Res<Image> {
        if let Some(p) = &self.background {
            return read_png(p);
        }
        let i = self.picture(name)?;
        self.volume.remove(name.strip_suffix(".png").unwrap_or(name));
        Ok(i)
    }
}

/// The layout's text and where the pictures are, as `p` says.
pub fn load(p: &MenuFiles) -> Res<(String, OwnArt)> {
    let mut art = OwnArt {
        background: p.background.clone(),
        dir: p.art.clone(),
        volume: BTreeMap::new(),
        beside: p.layout.as_ref().and_then(|l| Some(l.parent()?.to_path_buf())),
    };
    let read = game::read(&p.game).map_err(|e| e.to_string());
    match (&p.layout, read) {
        (Some(l), read) => {
            if let Ok(g) = read {
                art.volume = images(&g);
            }
            let text = std::fs::read_to_string(l).map_err(|e| format!("{}: {e}", l.display()))?;
            Ok((text, art))
        }
        (None, Ok(g)) => {
            art.volume = images(&g);
            crate::log(&format!("own files: {} ({} pictures)", p.game.display(), art.volume.len()));
            Ok((g.layout, art))
        }
        (None, Err(e)) => Err(format!(
            "The game's own files, the folder content/game next to the program, are missing or damaged. Copy that folder \
             again from where you got the game; your saves and installed games are not part of it. ({e})"
        )),
    }
}

fn images(g: &GameFiles) -> BTreeMap<String, Image> {
    let one = |p: &ovol::models::records::ui2d::Piece| {
        let t = g.art.images.get(p.image as usize)?;
        match &t.pixels {
            Pixels::Rgba8(rgba) => Some((p.name.clone(), Image { width: t.width, height: t.height, rgba: rgba.clone() })),
            _ => None,
        }
    };
    g.art.pieces.iter().filter_map(one).collect()
}
