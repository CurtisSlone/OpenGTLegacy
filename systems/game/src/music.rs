//! The Music page: the installed songs by title and the player's own, played and stopped, and the controllers' and the
//! keyboard's next and previous song.
//!
//! The titles' songs are the installs' ([`audio::songs`]), read on a worker from the first menu tick. The game's state holds
//! where the page's highlight is and counts what was asked; what plays is the window's sound, which hears of it through the
//! snapshot and tells the drawing which song it is ([`shown`]). A replay shows the page and plays nothing.
//!
//! The player's own songs are the window's too. The game is told only how many there are ([`crate::GameCommand::MySongs`],
//! recorded), so their tab has as many rows on a replay; the drawing writes their names in.

use std::path::PathBuf;
use std::sync::Arc;

use audio::music::{Asks, Now};
use audio::songs::{Song, SongId, Songs, Title};
use engine_controller::PadSnapshot;
use menu::options::{Kind, Model, Outcome, Row, Sheet, Tab};

use crate::options::RowPage;
use crate::{Game, Prefetch};

/// The first [`crate::pad::Controls::generation`] with next and previous on Select and R1 or L1 (Select does nothing else
/// from then on), the songs of a title in two lists, the player's own, and the Race music and Song display rows.
pub const PLAYER: u8 = 14;

/// A song's row (all have this key: the tab, the sheet and the place in it say which).
const SONG: &str = "song";

/// Next or previous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    Next,
    Previous,
}

impl Skip {
    pub const ALL: [Skip; 2] = [Skip::Next, Skip::Previous];

    /// In a recording.
    pub fn word(self) -> &'static str {
        match self {
            Skip::Next => "next",
            Skip::Previous => "previous",
        }
    }

    pub fn parse(w: &str) -> Option<Skip> {
        Skip::ALL.into_iter().find(|s| s.word() == w)
    }
}

/// Select with R1 or L1 on one controller. An R1 or L1 that goes down while Select is held skips, and is hidden from all else
/// until it is let go (also when Select comes up first). One that was down before Select is what it was.
#[derive(Clone, Copy, Debug, Default)]
pub struct Combo {
    /// A state was seen (what is held as a controller comes is no press).
    seen: bool,
    down: [bool; 2],
    hidden: [bool; 2],
}

impl Combo {
    /// Reads a state and takes the hidden buttons out of it; what was skipped.
    pub fn take(&mut self, s: &mut PadSnapshot) -> Option<Skip> {
        let mut out = None;
        let select = s.back;
        for (k, (b, skip)) in [&mut s.rb, &mut s.lb].into_iter().zip(Skip::ALL).enumerate() {
            if *b && !self.down[k] && self.seen && select {
                self.hidden[k] = true;
                out = Some(skip);
            }
            self.down[k] = *b;
            self.hidden[k] &= *b;
            *b &= !self.hidden[k];
        }
        self.seen = true;
        out
    }
}

#[derive(Default)]
pub struct Page {
    reading: Option<Prefetch<Arc<Songs>>>,
    songs: Option<Arc<Songs>>,
    /// How many songs the player has (the window said so).
    pub mine: usize,
    /// How many the rows were made for (None: not made yet).
    made: Option<usize>,
    /// What was asked of the music.
    pub asks: Asks,
}

impl Page {
    pub(crate) fn read_ahead(&mut self, roots: &[PathBuf]) {
        if self.reading.is_none() {
            let roots = roots.to_vec();
            self.reading = Some(Prefetch::start("music-list", move || Songs::shared(&roots)));
        }
    }

    /// The songs (waited for when they are still being read).
    fn songs(&mut self, roots: &[PathBuf]) -> Arc<Songs> {
        if let Some(s) = &self.songs {
            return s.clone();
        }
        let read = self.reading.replace(Prefetch::Taken).and_then(Prefetch::take);
        let s = read.unwrap_or_else(|| Songs::shared(roots));
        self.songs = Some(s.clone());
        s
    }

    pub(crate) fn skip(&mut self, s: Skip) {
        let n = &mut self.asks.skips[s as usize];
        *n = n.wrapping_add(1);
    }
}

/// `75` as `1:15`.
pub fn length(seconds: f32) -> String {
    let s = seconds.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The artist (when told), and the length or that it plays.
fn value(artist: &str, rest: &str) -> String {
    if artist.is_empty() { rest.to_string() } else { format!("{artist}   {rest}") }
}

/// A tab of the page: its name and its lists, each a heading and its songs.
struct Lists {
    name: &'static str,
    lists: Vec<(&'static str, Vec<SongId>)>,
}

/// The tab of the player's own songs.
const MINE: &str = "My Music";

/// The page's tabs. `mine`: how many songs the player has (None: the page from before they had any there, one list a title).
fn tabs(songs: &Songs, mine: Option<usize>) -> Vec<Lists> {
    let ids = |title, n: usize| (0..n).map(move |song| SongId { title, song });
    let games = songs.titles.iter().filter(|t| t.title != Title::Mine && !t.songs.is_empty());
    let mut out: Vec<Lists> = games
        .map(|t| {
            let all = ids(t.title, t.songs.len());
            if mine.is_none() {
                return Lists { name: t.title.name(), lists: vec![("", all.collect())] };
            }
            let name = match t.title {
                Title::Gt1 => "GT1",
                Title::Gt2 => "GT2",
                Title::Gt3 => "GT3",
                Title::Gt4 => "GT4",
                Title::Mine => MINE,
            };
            let (bands, games) = all.partition::<Vec<_>, _>(|id| songs.get(*id).is_some_and(Song::by_a_band));
            let lists = [("Artists", bands), ("Game Music", games)];
            Lists { name, lists: lists.into_iter().filter(|l| !l.1.is_empty()).collect() }
        })
        .collect();
    out.extend(mine.map(|n| Lists { name: MINE, lists: vec![("", ids(Title::Mine, n).collect())] }));
    out
}

fn song_row(s: Option<&Song>, plays: bool) -> Row {
    let none = Song::default();
    let s = s.unwrap_or(&none);
    let rest = match s.seconds {
        _ if plays => "Playing".to_string(),
        // (a file that does not say how long it is)
        n if n <= 0.0 => String::new(),
        n => length(n.round()),
    };
    Row { key: SONG, name: s.name.clone(), value: value(&s.artist, &rest), note: String::new(), kind: Kind::Act }
}

/// The page. `now`: the song that plays.
fn model(songs: &Songs, mine: Option<usize>, now: Option<SongId>) -> Model {
    let tab = |t: Lists| {
        let many = t.lists.len() > 1;
        let sheet = |(name, ids): (&'static str, Vec<SongId>)| {
            let rows: Vec<Row> = ids.iter().map(|id| song_row(songs.get(*id), now == Some(*id))).collect();
            let value = if many { format!("{} songs", rows.len()) } else { String::new() };
            Sheet { name, value, rows }
        };
        let mut sheets: Vec<Sheet> = t.lists.into_iter().map(sheet).collect();
        if t.name == MINE && sheets.iter().all(|s| s.rows.is_empty()) {
            let note = "MP3, OGG, FLAC or WAV files in the game's music folder, from the next start.".into();
            let row = Row { key: "none", name: "No songs yet".into(), value: String::new(), note, kind: Kind::Show };
            sheets = vec![Sheet { rows: vec![row], ..Sheet::default() }];
        }
        Tab { name: t.name, sheets, note: "" }
    };
    let tabs: Vec<Tab> = tabs(songs, mine).into_iter().map(tab).collect();
    let about = if tabs.is_empty() { vec!["No songs are installed.".to_string()] } else { Vec::new() };
    let tabs = if tabs.is_empty() { vec![Tab::of("", Vec::new())] } else { tabs };
    Model { title: "Music".into(), tabs, about, wide: true }
}

/// What the drawing writes into the page: the player's songs by name and which song plays, with what it was made from (it
/// is made again only when that changes: there may be thousands of rows).
#[derive(Default)]
pub struct Shown {
    of: Option<(Arc<Songs>, Option<usize>, Option<SongId>)>,
    model: Arc<Model>,
}

impl Shown {
    /// Page `m` of the game's, as the window's `songs` have it.
    pub fn page(&mut self, m: &Model, songs: &Arc<Songs>, now: Option<Now>) -> &Arc<Model> {
        let mine = m.tabs.last().filter(|t| t.name == MINE).map(|t| match t.sheets.first().map(|s| &s.rows[..]) {
            Some([r]) if r.key != SONG => 0,
            rows => rows.map_or(0, <[Row]>::len),
        });
        let id = now.map(|n| n.id);
        let same = |(s, n, i): &(Arc<Songs>, _, _)| Arc::ptr_eq(s, songs) && (*n, *i) == (mine, id);
        if !self.of.as_ref().is_some_and(same) {
            self.of = Some((songs.clone(), mine, id));
            self.model = Arc::new(model(songs, mine, id));
        }
        &self.model
    }
}

/// The race music the player can choose, in the words of its Options row.
pub(crate) fn groups_note() -> &'static str {
    "What races play. Game Music: written for the games. My Music: your own files."
}

impl Game {
    /// How many songs of the player's the page has (None: a session from before they were on it).
    fn mine(&self) -> Option<usize> {
        (self.session.controls.generation >= PLAYER).then_some(self.music.mine)
    }

    pub(crate) fn music_sync(&mut self) {
        // (made once, and again only when the player's songs come: the titles' do not change while the game runs)
        let mine = self.mine();
        if self.music.made != Some(mine.unwrap_or(0)) || self.menu.music.model().tabs.is_empty() {
            let songs = self.music.songs(&self.session.roots);
            self.menu.music.set_model(model(&songs, mine, None));
            self.music.made = Some(mine.unwrap_or(0));
        }
    }

    pub(crate) fn music_outcome(&mut self, out: Outcome) {
        match out {
            Outcome::Leave => {
                self.menu.rows_mut(RowPage::Music).close();
                self.menu.menu.to_side(&self.menu.layout);
            }
            Outcome::Act(SONG) => {
                let songs = self.music.songs(&self.session.roots);
                let p = &self.menu.music;
                let id = tabs(&songs, self.mine()).get(p.tab).and_then(|t| {
                    // (as the page: a list picked on a tab that has fewer is its first)
                    let (_, ids) = t.lists.get(p.pick).or(t.lists.first())?;
                    ids.get(p.sel).copied()
                });
                self.music.asks.chosen = (self.music.asks.chosen.0.wrapping_add(1), id);
            }
            _ => {}
        }
    }

    /// The controllers' states of slot `i` as the rest of the game sees them: without the buttons of a skip, and for the menus
    /// without Select.
    pub(crate) fn pad_read(&mut self, i: usize, s: &PadSnapshot) -> (PadSnapshot, PadSnapshot) {
        let mut s = *s;
        if self.session.controls.generation < PLAYER {
            return (s, s);
        }
        if let Some(skip) = self.input.combos[i].take(&mut s) {
            self.music.skip(skip);
        }
        (s, PadSnapshot { back: false, ..s })
    }
}

#[cfg(test)]
mod tests;
