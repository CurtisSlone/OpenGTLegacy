//! The list of songs the window's sound plays and its pages name: the installs' and the player's own, the files of
//! the folder `music` beside the game. A thread of its own lists them, the installs' first. The installs' list is
//! read once for the window and the game's Music page alike ([`Songs::shared`]); the game's state hears only how
//! many songs the player has. Also here: the music of a headless run (`--music-seed SEED`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(feature = "window")]
use std::sync::mpsc::Receiver;

use audio::music::{Music, Now};
use audio::songs::Songs;
use engine_audio::{Command, Mixer};
use engine_ui::cfg::flag;
use engine_ui::{Cfg, exe_dir};

use crate::sound_headless::RATE;
use crate::sound_rows::scene;

/// The folder of the player's songs: `--music-dir`, else the line of that name in `game.cfg`, else `music` beside the game.
pub(crate) fn folder(args: &[String]) -> PathBuf {
    let dir = exe_dir();
    let line = || {
        let cfg = Cfg::read(&dir.join("game.cfg")).lines;
        cfg.into_iter().find(|(k, _)| k == "music-dir").map(|(_, v)| dir.join(v))
    };
    flag(args, "--music-dir").map(PathBuf::from).or_else(line).unwrap_or_else(|| dir.join("music"))
}

/// What the folder's `README.txt` says, written with the folder.
#[cfg(feature = "window")]
const README: &str = "Your own music: MP3, OGG, FLAC and WAV files, in folders too. The game lists them when it starts.\n";

/// Makes the folder when it is not there.
#[cfg(feature = "window")]
fn make(folder: &Path) {
    if folder.exists() {
        return;
    }
    let made = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(folder.join("README.txt"), README));
    if let Err(e) = made {
        crate::log(&format!("music: {}: {e}", folder.display()));
    }
}

/// The window's list.
#[cfg(feature = "window")]
#[derive(Default)]
pub(crate) struct SongList {
    /// As far as it is read (None: not yet).
    pub songs: Option<Arc<Songs>>,
    reading: Option<Receiver<(Arc<Songs>, Vec<String>)>>,
    /// The game was told how many the player has.
    pub told: bool,
}

#[cfg(feature = "window")]
impl SongList {
    /// Starts reading the installs under `roots`, then `folder`, which it makes when it is not there.
    pub(crate) fn start(roots: Vec<PathBuf>, folder: PathBuf) -> SongList {
        let (tx, rx) = std::sync::mpsc::channel();
        let job = move || {
            let songs = Songs::shared(&roots);
            // (the window is gone: nobody to tell)
            if tx.send((songs.clone(), songs.said.clone())).is_err() {
                return;
            }
            make(&folder);
            let (mine, said) = audio::mine::list(&folder);
            let _ = tx.send((Arc::new(songs.with_mine(mine)), said));
        };
        let reading = match std::thread::Builder::new().name("music-list".into()).spawn(job) {
            Ok(_) => Some(rx),
            Err(e) => {
                crate::log(&format!("music: none (no thread: {e})"));
                None
            }
        };
        SongList { reading, ..SongList::default() }
    }

    /// More of the list, when there is.
    pub(crate) fn news(&mut self) -> Option<Arc<Songs>> {
        let (songs, said) = self.reading.as_ref()?.try_recv().ok()?;
        said.iter().for_each(|l| crate::log(l));
        if songs.mine().is_some() {
            self.reading = None;
        }
        self.songs = Some(songs);
        self.songs.clone()
    }

    /// How many songs the player has, once for each game.
    pub(crate) fn mine(&mut self) -> Option<usize> {
        let n = self.songs.as_ref()?.mine()?.len();
        (!std::mem::replace(&mut self.told, true)).then_some(n).filter(|n| *n > 0)
    }
}

/// The whole list at once: the installs' and, when `--music-dir` names a folder, the player's own from there.
pub(crate) fn read(args: &[String], roots: &[PathBuf]) -> (Songs, Vec<String>) {
    let songs = Songs::shared(roots);
    let mut said = songs.said.clone();
    let mine = flag(args, "--music-dir").map(|d| audio::mine::list(Path::new(&d)));
    let (mine, more) = mine.unwrap_or_default();
    said.extend(more);
    (songs.with_mine(mine), said)
}

/// The music of a headless run that has no other sound, mixed as fast as the run goes and heard by nobody: for the pictures of
/// what plays.
pub(crate) struct Unheard {
    music: Music,
    mixer: Mixer,
}

impl Unheard {
    pub(crate) fn new(songs: Arc<Songs>, seed: u64) -> Unheard {
        Unheard { music: Music::new(songs, RATE, 1.0, seed), mixer: Mixer::new(RATE) }
    }

    /// One tick: the song that plays after it.
    pub(crate) fn tick(&mut self, s: &game::Snapshot) -> Option<Now> {
        self.music.set_race(s.host.race_music);
        let cs = self.music.frame(scene(s, true), s.music, &mut |l| crate::log(&format!("{l} at tick {}", s.tick)));
        cs.into_iter().for_each(|c: Command| self.mixer.apply(c));
        let n = (u64::from(RATE) / s.rate.hz()) as usize;
        self.music.wait_for(n);
        self.mixer.render(&mut vec![[0.0; 2]; n]);
        self.music.playing()
    }
}

/// What `music-volume` is now for a `game.cfg` from before it stood on its own, when it was a part of `volume`: their product,
/// so the music is as loud as it was. None: nothing to change (it has the line [`OWN`], or neither level).
pub(crate) fn music_volume(cfg: &[(String, String)]) -> Option<u8> {
    let line = |key: &str| cfg.iter().rev().find(|(k, _)| k.replace('_', "-") == key).map(|(_, v)| v.trim());
    if line(OWN.0).is_some() || (line("volume").is_none() && line("music-volume").is_none()) {
        return None;
    }
    // (a line that is wrong counts as none, as everywhere)
    let level = |key, was| line(key).and_then(|v| v.parse::<u32>().ok()).filter(|n| *n <= 100).unwrap_or(was);
    Some(((level("volume", 80) * level("music-volume", 100) + 50) / 100) as u8)
}

/// The line of a `game.cfg` whose music volume stands on its own. It is written with every level the game writes there.
pub(crate) const OWN: (&str, &str) = ("volumes", "own");

#[cfg(test)]
mod tests;
