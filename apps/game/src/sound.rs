//! The window's sound: the audio device opened with the window, fed from each tick's snapshot on the window's
//! thread. The mixer runs on the device's own thread. Nothing here touches the game, so the ticks, their hashes and
//! the recordings are the same with or without sound. Headless runs and `--replay` open no device. No device (or a
//! build without one) is one line in game.log, and the game runs silent.
//!
//! The device is opened on a thread of its own. When it goes away (headphones pulled, another default device picked)
//! or there was none, one is looked for again every [`RETRY`]. A new one gets the level, the reverb and whatever
//! plays at that moment from its start.
//!
//! The race's sound is [`audio::race`]'s: here it reads its recordings on worker threads, and a player's car with
//! none plays the made-up engine tone. Nothing of a race plays while its recordings or its picture load.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use audio::music::{Music, Now};
use audio::race::{Listen, Note, Race, Reading};
use audio::songs::{RaceMusic, Songs};
use engine_audio::{Command, Opening, Output, ReverbSetting};
use game::Snapshot;
use game::options::Host;

use crate::log;
use crate::sound_rows::{heard, scene, tick};

/// game.log's line for a note of the race's sound.
fn line(n: Note) -> String {
    match n {
        Note::Plays { car, banks } => format!("sound: {car} plays {}", audio::race::plays(banks)),
        Note::NoRecord { car } => {
            format!("sound: {car} has no engine sound record (an older install?); the made-up engine plays")
        }
        Note::Failed { car, why } => format!("sound: {car}: {why}; the made-up engine plays"),
        Note::NoCarThread { why } => format!("sound: no loading thread ({why}); the made-up engine plays"),
        Note::NoStartThread { why } => format!("sound: no loading thread ({why}); the start has no beeps"),
        Note::Start { why } => format!("sound: the start's beeps: {why}"),
        Note::Others(line) => line,
    }
}

/// How long after a device was lost, or not found, one is looked for again.
const RETRY: Duration = Duration::from_secs(3);

pub(crate) struct Sound {
    /// The device in use (None: being opened, or none there).
    out: Option<Output>,
    opening: Option<Opening>,
    /// When a device is looked for next, while there is none.
    retry: Instant,
    /// "No device" was said (once, until one is found).
    said_none: bool,
    /// Starts opening a device ([`Output::open_later`]; a test's own).
    opener: fn() -> Opening,
    /// What a new device is told first.
    master: f32,
    reverb: ReverbSetting,
    /// The race's cars and the start's beeps.
    race: Race,
    /// The menus' sounds (None: no GT2 install, or they do not read), their level, and the count last heard.
    menu: Option<audio::menu::MenuSounds>,
    menu_level: f32,
    cues: Option<u32>,
    /// The music (None: its list is still being read), its list, its level and what races play.
    music: Option<Music>,
    songs: Option<Arc<Songs>>,
    music_level: f32,
    race_music: RaceMusic,
}

impl Sound {
    /// Opens the default output device at the host's levels, with GT2's boot reverb and menu sounds from the first
    /// GT2 install among `roots`. None (logged) when this build has no device support.
    pub(crate) fn open(host: &Host, roots: &[PathBuf]) -> Option<Sound> {
        if !engine_audio::DEVICE {
            log("sound: none (this build has no audio device support); the game runs without sound");
            return None;
        }
        let (reverb, from) = audio::reverb::boot(roots);
        log(&crate::sound_headless::reverb_line(&from));
        let menu = audio::menu::MenuSounds::load(roots).unwrap_or_else(|e| {
            log(&format!("sound: no menu sounds: {e}"));
            None
        });
        let race = Race::load(roots, Reading::LIVE, Listen::default(), &mut |n| log(&line(n)));
        Some(Sound::new(Output::open_later, reverb, menu, host, race))
    }

    fn new(
        opener: fn() -> Opening,
        reverb: ReverbSetting,
        menu: Option<audio::menu::MenuSounds>,
        host: &Host,
        race: Race,
    ) -> Sound {
        Sound {
            out: None,
            opening: Some(opener()),
            retry: Instant::now(),
            said_none: false,
            opener,
            master: level(host.volume),
            reverb,
            race,
            menu,
            menu_level: level(host.menu_volume),
            cues: None,
            music: None,
            songs: None,
            music_level: music_level(host),
            race_music: host.race_music,
        }
    }

    /// The levels (percent), changed while it plays.
    pub(crate) fn set_levels(&mut self, host: &Host) {
        self.master = level(host.volume);
        self.send(vec![Command::Master(self.master)]);
        self.menu_level = level(host.menu_volume);
        self.music_level = music_level(host);
        self.race_music = host.race_music;
        if let Some(m) = &mut self.music {
            m.set_race(host.race_music);
        }
        let cs = self.music.as_mut().map(|m| m.set_level(self.music_level));
        self.send(cs.unwrap_or_default());
    }

    /// The songs there are, as far as they are listed ([`crate::songs::SongList`]).
    pub(crate) fn set_songs(&mut self, songs: Arc<Songs>) {
        if let Some(m) = &mut self.music {
            m.set_songs(songs.clone());
        }
        self.songs = Some(songs);
    }

    /// The device looked after at `now`: its errors to the log, one that ended dropped, a new one looked for while
    /// there is none, and told what plays when it came.
    fn device(&mut self, now: Instant) {
        let errors = self.out.as_ref().map(Output::errors).unwrap_or_default();
        for e in &errors {
            log(&format!("sound: device error: {}", e.text));
        }
        if errors.iter().any(|e| e.ended) {
            log("sound: the device is gone; looking for another");
            self.out = None;
            self.retry = now;
        }
        if self.out.is_none() && self.opening.is_none() && now >= self.retry {
            self.opening = Some((self.opener)());
        }
        let Some(rx) = &self.opening else { return };
        let got = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the audio device's thread stopped".into()),
        };
        self.opening = None;
        match got {
            Ok(out) => {
                log(&format!("sound: {}, volume {:.0}", out.description, self.master * 100.0));
                if let Some(m) = &mut self.music {
                    m.new_device(out.rate);
                }
                self.out = Some(out);
                self.said_none = false;
                // (what the old mixer was playing is forgotten, so the next frame starts it in this one)
                self.race.forget();
                self.send(vec![
                    Command::Master(self.master),
                    Command::Reverb(Some(self.reverb.clone())),
                ]);
            }
            Err(e) => {
                self.retry = now + RETRY;
                if !std::mem::replace(&mut self.said_none, true) {
                    log(&format!("sound: none ({e}); silent until a device is there"));
                }
            }
        }
    }

    fn send(&self, cs: Vec<Command>) {
        let Some(out) = &self.out else { return };
        for c in cs {
            out.send(c);
        }
    }

    /// One tick's snapshot: the race's sound, the menus' and the music for it. `shown`: the race's picture is there
    /// (until then the Loading page shows, and nothing of the race is heard).
    pub(crate) fn snapshot(&mut self, s: &Snapshot, shown: bool) {
        self.device(Instant::now());
        let race = heard(s).map(tick);
        let cs = self.race.frame(race.as_ref(), shown, &mut |n| log(&line(n)));
        self.send(cs);
        // (the first snapshot only sets the count)
        let (n, cue) = s.cues;
        if let (Some(heard), Some(c), Some(m)) = (self.cues, cue, &self.menu)
            && heard != n
        {
            self.send(m.play(c as usize, self.menu_level));
        }
        self.cues = Some(n);
        self.play_music(s, shown);
    }

    /// The music for one tick's snapshot.
    fn play_music(&mut self, s: &Snapshot, shown: bool) {
        // (no device: nothing to decode for)
        let Some(out) = &self.out else { return };
        if self.music.is_none()
            && let Some(songs) = &self.songs
        {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let seed = now.map_or(1, |t| t.as_nanos() as u64);
            let mut m = Music::new(songs.clone(), out.rate, self.music_level, seed);
            m.set_race(self.race_music);
            self.music = Some(m);
        }
        let Some(m) = &mut self.music else { return };
        let cs = m.frame(scene(s, shown), s.music, &mut |l| log(&l));
        self.send(cs);
    }

    /// The song that plays.
    pub(crate) fn playing(&self) -> Option<Now> {
        self.music.as_ref().and_then(Music::playing)
    }
}

/// The music's level (0: off).
fn music_level(h: &Host) -> f32 {
    if h.music { level(h.music_volume) } else { 0.0 }
}

/// A volume in percent as a level.
fn level(percent: u8) -> f32 {
    f32::from(percent.min(100)) / 100.0
}

#[cfg(test)]
mod tests;
