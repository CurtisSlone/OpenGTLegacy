//! The songs the installs hold and the player's own ([`crate::mine`]), and reading one a piece at a time. No install
//! keeps anything for this: the songs are the disc files every install already stores.
//!
//! | Title | Songs | Their list |
//! |---|---|---|
//! | GT1 | `MUSIC.DAT.xa`: XA sound, four songs' sectors taking turns | `SYSTEM.DAT`: names and sectors |
//! | GT2 | `MUSIC.DAT.xa`, the same | a table in its program: names and sectors |
//! | GT3, GT4 | one `.ads` file a song: PS ADPCM, the sides taking turns | `ads.inf`: groups of {file, title, artist} |
//!
//! [`Songs::read`] reads the lists ([`Songs::shared`]: once for all who ask); [`Reader`] reads a song, one stored
//! chunk (1 MiB, about 6 s of sound) at a time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use engine_audio::{adpcm, xa};
use ovol::io::read::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::origin::Origin;

use crate::le;

/// Whose songs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Title {
    Gt1,
    #[default]
    Gt2,
    Gt3,
    Gt4,
    /// The player's own.
    Mine,
}

impl Title {
    /// The games.
    pub const ALL: [Title; 4] = [Title::Gt1, Title::Gt2, Title::Gt3, Title::Gt4];

    pub fn name(self) -> &'static str {
        match self {
            Title::Gt1 => "Gran Turismo",
            Title::Gt2 => "Gran Turismo 2",
            Title::Gt3 => "Gran Turismo 3",
            Title::Gt4 => "Gran Turismo 4",
            Title::Mine => "My Music",
        }
    }

    /// The title a content ID is of (`gt3-trialmt`; None: one of the game's own).
    pub fn of(id: &str) -> Option<Title> {
        match id.get(..4)? {
            "gt1-" => Some(Title::Gt1),
            "gt2-" => Some(Title::Gt2),
            "gt3-" => Some(Title::Gt3),
            "gt4-" => Some(Title::Gt4),
            _ => None,
        }
    }
}

/// What a title plays a song for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Use {
    #[default]
    Race,
    Menu,
}

impl Use {
    /// How loud its songs are at full volume. Every title's race songs are about as loud (-10.4 to -11.1 dB on average): these
    /// put them 12 dB under an engine at full throttle. The menus have no engines (measured).
    pub fn level(self) -> f32 {
        match self {
            Use::Race => 0.32,
            Use::Menu => 0.5,
        }
    }
}

/// The artists whose race songs were written for the games; every other race song is a band's. This is the whole list: GT3
/// has 5 such songs and GT4 10, GT1 and GT2 none.
const GAME_ARTISTS: [&str; 3] = ["daiki kasho", "Synthetic", "Masahiro Andoh"];

/// Which songs a race plays (Options, `race-music`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum RaceMusic {
    /// The race songs of the title its course comes from.
    #[default]
    Course,
    Artists,
    Game,
    Mine,
    Everything,
}

impl RaceMusic {
    /// In the order of the Options row, with their words in `game.cfg`.
    pub const ALL: [(RaceMusic, &str); 5] = [
        (RaceMusic::Course, "course"),
        (RaceMusic::Artists, "artists"),
        (RaceMusic::Game, "game-music"),
        (RaceMusic::Mine, "my-music"),
        (RaceMusic::Everything, "everything"),
    ];

    pub fn id(self) -> &'static str {
        RaceMusic::ALL.iter().find(|(r, _)| *r == self).map_or("", |(_, id)| id)
    }

    pub fn of(id: &str) -> Option<RaceMusic> {
        RaceMusic::ALL.iter().find(|(_, w)| *w == id).map(|(r, _)| *r)
    }

    /// On the Options row.
    pub fn name(self) -> &'static str {
        match self {
            RaceMusic::Course => "All of the game's",
            RaceMusic::Artists => "Artists",
            RaceMusic::Game => "Game Music",
            RaceMusic::Mine => "My Music",
            RaceMusic::Everything => "Everything",
        }
    }
}

/// A song, by its place in its title's list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct SongId {
    pub title: Title,
    pub song: usize,
}

/// A stored disc file: its install, its disc part and its number there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    root: PathBuf,
    part: String,
    file: u32,
}

/// Where a song's sound is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sound {
    #[default]
    None,
    /// Every fourth sector from `start`, up to `end`.
    Xa { file: File, start: u32, end: u32 },
    Ads { file: File },
    /// A file of the player's.
    Own(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub name: String,
    /// Empty: not told.
    pub artist: String,
    pub seconds: f32,
    pub plays: Use,
    pub(crate) sound: Sound,
}

impl Song {
    /// A race song by a band (not one written for the game, and no menu tune).
    pub fn by_a_band(&self) -> bool {
        self.plays == Use::Race && !GAME_ARTISTS.iter().any(|a| a.eq_ignore_ascii_case(&self.artist))
    }

    /// Name and artist.
    pub fn shown(&self) -> String {
        if self.artist.is_empty() { self.name.clone() } else { format!("{}, {}", self.name, self.artist) }
    }
}

/// A title's songs, in its own order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TitleSongs {
    pub title: Title,
    pub songs: Vec<Song>,
}

/// Every installed song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Songs {
    pub titles: Vec<TitleSongs>,
    /// What to write to the log: each title's count, and what could not be read.
    pub said: Vec<String>,
}

impl Songs {
    /// The songs of the installs under `roots`. One that cannot be read is said and left out.
    pub fn read(roots: &[PathBuf]) -> Songs {
        let mut out = Songs::default();
        for title in Title::ALL {
            let read = roots.iter().find_map(|root| title_songs(title, root).transpose());
            let songs = match read {
                Some(Ok(s)) => s,
                Some(Err(e)) => {
                    out.said.push(format!("music: {}: {e}", title.name()));
                    Vec::new()
                }
                None => Vec::new(),
            };
            if !songs.is_empty() {
                let race = songs.iter().filter(|s| s.plays == Use::Race).count();
                out.said.push(format!("music: {}: {race} race songs, {} for menus", title.name(), songs.len() - race));
            }
            out.titles.push(TitleSongs { title, songs });
        }
        out
    }

    /// [`Songs::read`], done once for a set of installs and shared: a later call with the same `roots` gives the
    /// same list, until an install changes ([`Ovol::stamp`]). A call that comes while another reads waits for it.
    pub fn shared(roots: &[PathBuf]) -> Arc<Songs> {
        type Read = BTreeMap<Vec<PathBuf>, (Vec<String>, Arc<Songs>)>;
        static READ: Mutex<Read> = Mutex::new(BTreeMap::new());
        let stamps: Vec<String> = roots.iter().map(|r| Ovol::stamp(r)).collect();
        let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, songs)) = read.get(roots).filter(|r| r.0 == stamps) {
            return songs.clone();
        }
        let songs = Arc::new(Songs::read(roots));
        read.insert(roots.to_vec(), (stamps, songs.clone()));
        songs
    }

    /// Every title's songs of one use.
    pub fn all(&self, plays: Use) -> Vec<SongId> {
        self.titles.iter().flat_map(|t| used(t, plays)).collect()
    }

    /// The songs of `title` for `plays`; with none, those of the first title that has some (GT2's first: it is the game the
    /// menus are closest to).
    pub fn of(&self, title: Title, plays: Use) -> Vec<SongId> {
        [title, Title::Gt2, Title::Gt1, Title::Gt3, Title::Gt4]
            .iter()
            .filter_map(|t| self.titles.iter().find(|s| s.title == *t))
            .map(|t| used(t, plays))
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    }

    /// The songs a race on one of `title`'s courses plays of the group `of`: the title's own, else every other title's.
    /// Empty: nothing installed has any.
    pub fn race(&self, title: Title, of: RaceMusic) -> Vec<SongId> {
        let all = self.all(Use::Race);
        let pick = |want: &dyn Fn(SongId) -> bool| all.iter().copied().filter(|id| want(*id)).collect::<Vec<_>>();
        let band = match of {
            RaceMusic::Course => return self.of(title, Use::Race),
            RaceMusic::Everything => return all,
            RaceMusic::Mine => return pick(&|id| id.title == Title::Mine),
            RaceMusic::Artists => true,
            RaceMusic::Game => false,
        };
        let games = pick(&|id| id.title != Title::Mine && self.get(id).is_some_and(|s| s.by_a_band() == band));
        let own: Vec<SongId> = games.iter().copied().filter(|id| id.title == title).collect();
        if own.is_empty() { games } else { own }
    }

    /// The songs on the same list of the Music page as `id`: its title's bands, or its title's game music and menu tunes, or
    /// the player's.
    pub fn beside(&self, id: SongId) -> Vec<SongId> {
        let Some(t) = self.titles.iter().find(|t| t.title == id.title) else { return Vec::new() };
        let band = |s: &Song| t.title == Title::Mine || s.by_a_band();
        let of = self.get(id).map(band);
        let same = |(_, s): &(usize, &Song)| Some(band(s)) == of;
        t.songs.iter().enumerate().filter(same).map(|(song, _)| SongId { title: t.title, song }).collect()
    }

    /// The same songs with the player's own among them.
    pub fn with_mine(&self, songs: Vec<Song>) -> Songs {
        let mut out = self.clone();
        out.titles.retain(|t| t.title != Title::Mine);
        out.titles.push(TitleSongs { title: Title::Mine, songs });
        out
    }

    /// The player's own (None: not listed yet).
    pub fn mine(&self) -> Option<&[Song]> {
        self.titles.iter().find(|t| t.title == Title::Mine).map(|t| &t.songs[..])
    }

    pub fn get(&self, id: SongId) -> Option<&Song> {
        self.titles.iter().find(|t| t.title == id.title)?.songs.get(id.song)
    }

    /// For the log.
    pub fn name(&self, id: SongId) -> String {
        self.get(id).map_or_else(|| format!("{id:?}"), |s| format!("{} ({})", s.shown(), id.title.name()))
    }
}

fn used(t: &TitleSongs, plays: Use) -> Vec<SongId> {
    let of = |(song, s): (usize, &Song)| (s.plays == plays).then_some(SongId { title: t.title, song });
    t.songs.iter().enumerate().filter_map(of).collect()
}

/// An install's disc files by name.
struct Disc {
    o: Arc<Ovol>,
    root: PathBuf,
    files: BTreeMap<String, (String, u32)>,
}

impl Disc {
    /// The files of `title` under `root` that `want` picks (None: no such install).
    fn read(title: Title, root: &Path, want: fn(&str) -> bool) -> Option<Disc> {
        let o = Ovol::shared(root).ok()?;
        let begins = match title {
            Title::Gt1 => "gt1-disc-",
            Title::Gt2 => "gt2-disc-",
            Title::Gt3 => "gt3-disc-",
            Title::Gt4 => "gt4-disc-",
            Title::Mine => return None,
        };
        let mut files = BTreeMap::new();
        for (_, v) in &o.volumes {
            for id in (0..v.index.ids() as u32).map(|n| v.index.id(n)).filter(|id| id.starts_with(begins)) {
                let key = Key { id: id.to_string(), kind: Kind::Origin.tag(), sub: 0 };
                let Some(Ok(origin)) = v.read_record::<Origin>(&key) else { continue };
                for (n, i) in (0..).zip(&origin.inputs).filter(|(_, i)| want(&i.name)) {
                    files.entry(i.name.clone()).or_insert_with(|| (id.to_string(), n));
                }
            }
        }
        (!files.is_empty()).then(|| Disc { o, root: root.to_path_buf(), files })
    }

    /// The first file `is` picks.
    fn find(&self, is: impl Fn(&str) -> bool) -> Option<(&str, File)> {
        self.files.iter().find(|(n, _)| is(n)).map(|(n, (part, file))| {
            (n.as_str(), File { root: self.root.clone(), part: part.clone(), file: *file })
        })
    }

    fn bytes(&self, f: &File, from: usize, n: usize) -> Result<Vec<u8>, String> {
        f.bytes(&self.o, from, n)
    }

    fn len(&self, f: &File) -> usize {
        let key = f.key();
        let row = self.o.volumes.iter().find_map(|(_, v)| v.find(&key));
        row.and_then(|r| usize::try_from(r.unpacked).ok()).unwrap_or(0)
    }
}

impl File {
    fn key(&self) -> Key {
        Key { id: self.part.clone(), kind: Kind::Source.tag(), sub: self.file }
    }

    /// `n` bytes from `from` (fewer at the end).
    fn bytes(&self, o: &Ovol, from: usize, n: usize) -> Result<Vec<u8>, String> {
        let key = self.key();
        let (_, v) = o.which(&key).ok_or_else(|| format!("{}: file {} is not installed", self.part, self.file))?;
        let b = v.unpacked_range(&key, from..from.saturating_add(n));
        b.ok_or("gone")?.map_err(|e| format!("{}: file {}: {e}", self.part, self.file))
    }
}

fn title_songs(title: Title, root: &Path) -> Result<Option<Vec<Song>>, String> {
    let want: fn(&str) -> bool = match title {
        Title::Gt1 => |n| [SYSTEM, MUSIC].contains(&last(n)),
        Title::Gt2 => |n| last(n) == MUSIC || is_program(last(n)),
        Title::Gt3 | Title::Gt4 => |n| last(n) == ADS_LIST || last(n).ends_with(".ads"),
        Title::Mine => return Ok(None),
    };
    let Some(disc) = Disc::read(title, root, want) else { return Ok(None) };
    let songs = match title {
        Title::Gt1 => {
            let Some((_, list)) = disc.find(|n| last(n) == SYSTEM) else { return Ok(None) };
            gt1_list(&disc.bytes(&list, 0, WHOLE)?)?
        }
        Title::Gt2 => {
            let Some((_, program)) = disc.find(|n| is_program(last(n))) else { return Ok(None) };
            gt2_list(&disc.bytes(&program, 0, WHOLE)?)?
        }
        Title::Gt3 | Title::Gt4 | Title::Mine => return ads_songs(title, &disc).map(Some),
    };
    let (_, file) = disc.find(|n| last(n) == MUSIC).ok_or("its music file is not installed")?;
    let sectors = disc.len(&file).saturating_sub(XA_HEAD) / SECTOR;
    let mut out: Vec<Song> = Vec::new();
    for x in songs {
        let end = x.end.min(sectors as u32);
        if x.start >= end {
            continue;
        }
        let seconds = ((end - x.start).div_ceil(TURNS) as usize * xa::FRAMES) as f32 / 37_800.0;
        let sound = Sound::Xa { file: file.clone(), start: x.start, end };
        // (GT1 lists a song once for every course that has it)
        if !out.iter().any(|s| s.name == x.name && s.seconds == seconds) {
            out.push(Song { name: x.name, artist: x.artist, seconds, plays: x.plays, sound });
        }
    }
    Ok(Some(out))
}

/// GT1's list, GT2's and GT1's music, GT3's and GT4's list.
const SYSTEM: &str = "SYSTEM.DAT";
const MUSIC: &str = "MUSIC.DAT.xa";
const ADS_LIST: &str = "ads.inf";
/// More than any list is.
const WHOLE: usize = 1 << 22;

/// A name without its folders.
fn last(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// `SCUS_944.88`: a PlayStation program's name.
fn is_program(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 11 && b[0] == b'S' && b[4] == b'_' && b[8] == b'.'
}

/// A song in the XA file, as a list has it: up to `end`, which is another's.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Listed {
    name: String,
    artist: String,
    start: u32,
    end: u32,
    plays: Use,
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    le::u32_at(b, at).map_err(|e| format!("its list is {e}"))
}

fn u16_at(b: &[u8], at: usize) -> Result<usize, String> {
    le::u16_at(b, at).map(usize::from).map_err(|e| format!("its list is {e}"))
}

fn text_at(b: &[u8], at: usize) -> Result<String, String> {
    let t = b.get(at..).ok_or_else(|| format!("a name past its list, at {at:#x}"))?;
    Ok(t.iter().take_while(|c| **c != 0).map(|c| char::from(*c)).collect())
}

/// GT1's `SYSTEM.DAT` (its sections follow each other, 4-byte aligned: title-gt1 `cars`): after the arcade cars, a key for
/// each piece of music, then {first sector, how many} and then a name, `artist: song`. The first ten are the races'; of the
/// others the menus' are kept (the rest are a few seconds long, or a result's).
fn gt1_list(d: &[u8]) -> Result<Vec<Listed>, String> {
    if d.get(..9) != Some(b"@(#)GTENV") {
        return Err("SYSTEM.DAT is not its list".into());
    }
    let (courses, bodies, arcade, music) = (u16_at(d, 0xC)?, u16_at(d, 0xE)?, u16_at(d, 0x10)?, u16_at(d, 0x12)?);
    let aligned = |at: usize| (at + 3) & !3;
    let byte = |at: usize| d.get(at).copied().map(usize::from).ok_or_else(|| format!("its list is cut at {at:#x}"));
    // `n` names, each with its length before it
    let past = |at: usize, n: usize| (0..n).try_fold(at, |at, _| Ok::<_, String>(at + 1 + byte(at)?)).map(aligned);
    let shown = past(0x48, courses)? + 16 * courses;
    let cars = past(aligned(shown), courses)? + 0x20;
    let paints = aligned(cars + 6 * bodies);
    let names = (0..bodies).try_fold(paints, |at, _| Ok::<_, String>(at + 1 + 2 * byte(at)?)).map(aligned)?;
    let keys = aligned(past(names, bodies)? + 2 * arcade);
    let places = past(keys, music)?;
    let mut name = places + 8 * music;
    let mut out = Vec::new();
    for k in 0..music {
        let (start, n) = (u32_at(d, places + 8 * k)?, u32_at(d, places + 8 * k + 4)?);
        let t = text_at(d, name + 1)?;
        name += 1 + byte(name)?;
        let menus = ["RANKING", "Info", "Main And Arcade", "QUICK MENU", "GOODIES"];
        let (song, plays) = match menus.iter().position(|m| t == *m) {
            Some(m) => (["Ranking", "Info", "Main and Arcade", "Quick Menu", "Goodies"][m].to_string(), Use::Menu),
            None if k < GT1_RACE => (t, Use::Race),
            None => continue,
        };
        // (`File` is not an artist)
        let (artist, song) = match song.split_once(": ") {
            Some((a, s)) if a != "File" => (a.to_string(), s.to_string()),
            _ => (String::new(), song),
        };
        out.push(Listed { name: song, artist, start, end: start.saturating_add(n), plays });
    }
    Ok(out)
}

const GT1_RACE: usize = 10;

/// GT2's table of its music in the program: {name, first sector, the sector after the last}.
const GT2_TABLE: u32 = 0x8009_56B8;
/// How much further on a program may have it (the second build, as [`crate::reverb`]).
const GT2_MOVED: [u32; 2] = [0, 0x308];
const GT2_RACE: usize = 6;
/// The menu ones, by number, and the pages GT2 plays them on (their own names are only numbers).
const GT2_MENU: [(usize, &str); 4] = [(6, "Options"), (7, "Save and Load"), (8, "Results"), (20, "License Results")];

fn gt2_list(exe: &[u8]) -> Result<Vec<Listed>, String> {
    if !exe.starts_with(b"PS-X EXE") {
        return Err("its program is not one".into());
    }
    let load = u32_at(exe, 0x18)?;
    let at = |addr: u32| addr.checked_sub(load).map(|o| o as usize + 0x800).ok_or("an address before the program");
    let row = |table: usize, k: usize| -> Result<(String, u32, u32), String> {
        let at_row = table + 12 * k;
        Ok((text_at(exe, at(u32_at(exe, at_row)?)?)?, u32_at(exe, at_row + 4)?, u32_at(exe, at_row + 8)?))
    };
    // (the one whose rows read as songs)
    let is = |t: &usize| {
        (0..GT2_RACE).all(|k| {
            row(*t, k).is_ok_and(|(n, a, z)| (4..80).contains(&n.len()) && n.is_ascii() && a < z && z < 1 << 20)
        })
    };
    let tables = GT2_MOVED.iter().filter_map(|m| at(GT2_TABLE + m).ok());
    let table = tables.into_iter().find(is).ok_or("its list is not where it is known to be")?;
    let race = (0..GT2_RACE).map(|k| {
        let (n, start, end) = row(table, k)?;
        let (artist, name) = n.split_once(" - ").map_or((String::new(), n.clone()), |(a, s)| (a.into(), s.into()));
        Ok(Listed { name, artist, start, end, plays: Use::Race })
    });
    let menu = GT2_MENU.iter().map(|(k, name)| {
        let (_, start, end) = row(table, *k)?;
        Ok(Listed { name: name.to_string(), artist: String::new(), start, end, plays: Use::Menu })
    });
    race.chain(menu).collect()
}

/// GT3's and GT4's `ads.inf`: `MADS`, then groups of {their songs, how many}; a song is the offsets of {group, file, title,
/// artist, ..}. Answers each group's {file, title, artist}.
fn ads_list(b: &[u8], title: Title) -> Result<Vec<Vec<[String; 3]>>, String> {
    if !b.starts_with(b"MADS") {
        return Err("ads.inf is not its list".into());
    }
    let (groups, song) = if title == Title::Gt4 { (0x14, 0x18) } else { (0x10, 0x14) };
    // (the first group's songs come right after the groups)
    let end = u32_at(b, groups)? as usize;
    let count = end.checked_sub(groups).filter(|n| n % 8 == 0 && *n < 8 * 256).ok_or("ads.inf: its groups")? / 8;
    let group = |g: usize| {
        let (at, n) = (u32_at(b, groups + 8 * g)? as usize, u32_at(b, groups + 8 * g + 4)? as usize);
        let of = |k: usize| {
            let t = |j: usize| text_at(b, u32_at(b, at + song * k + 4 * j)? as usize);
            Ok([t(1)?, t(2)?, t(3)?])
        };
        if n > 1024 { Err("ads.inf: a group's count".to_string()) } else { (0..n).map(of).collect() }
    };
    (0..count).map(group).collect()
}

/// The group of the races' songs, in both.
const ADS_RACE: usize = 2;
/// The menu songs GT3's and GT4's lists have only a working name for, and what they are.
const ADS_NAMES: [(&str, &str); 3] = [("shortmenu-2", "Quick Menu"), ("qm-01", "Quick Menu 1"), ("qm-02", "Quick Menu 2")];
/// A menu song is at least this long, seconds (the groups' other pieces are jingles and award tunes).
const ADS_MENU_S: f32 = 60.0;

fn ads_songs(title: Title, disc: &Disc) -> Result<Vec<Song>, String> {
    let (list_name, list) = disc.find(|n| last(n) == ADS_LIST).ok_or("ads.inf is not installed")?;
    let folder = &list_name[..list_name.len() - ADS_LIST.len()];
    let groups = ads_list(&disc.bytes(&list, 0, WHOLE)?, title)?;
    let mut out: Vec<Song> = Vec::new();
    for (g, songs) in groups.into_iter().enumerate() {
        for [file, name, artist] in songs {
            let path = format!("{folder}{file}");
            let Some((_, at)) = disc.find(|n| n == path) else { continue };
            let Ok(head) = disc.bytes(&at, 0, 64).and_then(|b| AdsHead::of(&b)) else { continue };
            let seconds = head.seconds();
            let name = match ADS_NAMES.iter().find(|n| n.0 == name) {
                Some((_, n)) => n.to_string(),
                None => name,
            };
            // (GT4 has its photo tunes, all classical pieces, among the races')
            let plays = if g == ADS_RACE && !file.starts_with("photo_") { Use::Race } else { Use::Menu };
            if plays == Use::Menu && seconds < ADS_MENU_S || out.iter().any(|s| s.name == name && s.artist == artist) {
                continue;
            }
            out.push(Song { name, artist, seconds, plays, sound: Sound::Ads { file: at } });
        }
    }
    Ok(out)
}

/// A `.ads` file's head: `SShd`, then the sound under `SSbd`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AdsHead {
    rate: u32,
    /// How many bytes of a side come at a time.
    turn: usize,
    body: usize,
    bytes: usize,
}

impl AdsHead {
    fn of(b: &[u8]) -> Result<AdsHead, String> {
        let body = u32_at(b, 4)? as usize + 8;
        if !b.starts_with(b"SShd") || b.get(body..body + 4) != Some(b"SSbd") {
            return Err("not an .ads file".into());
        }
        let [kind, rate, sides, turn] = [u32_at(b, 8)?, u32_at(b, 12)?, u32_at(b, 16)?, u32_at(b, 20)?];
        let turn = turn as usize;
        if (kind, sides) != (0x10, 2) || !(8_000..=96_000).contains(&rate) {
            return Err(format!("its sound is of kind {kind:#x}, {sides} sides, {rate} Hz"));
        }
        if turn == 0 || !turn.is_multiple_of(adpcm::FRAME_BYTES) || turn > 1 << 16 {
            return Err(format!("its sides take turns of {turn} bytes"));
        }
        Ok(AdsHead { rate, turn, body: body + 8, bytes: u32_at(b, body + 4)? as usize })
    }

    fn seconds(&self) -> f32 {
        (self.bytes / 2 / adpcm::FRAME_BYTES * adpcm::SAMPLES_PER_FRAME) as f32 / self.rate as f32
    }
}

/// An XA file: its head, its sectors, and how many songs' sectors take turns in it.
const XA_HEAD: usize = 32;
const SECTOR: usize = 2336;
const TURNS: u32 = 4;
/// A sector's own head, and the bit in its third byte of a sector with sound.
const SECTOR_HEAD: usize = 8;
const HAS_SOUND: u8 = 0x04;
/// What is read at a time: one stored chunk.
const PIECE: usize = 1 << 20;

/// A song being read.
pub enum Reader {
    Disc(DiscReader),
    Own(Box<crate::mine::FileReader>),
}

impl Reader {
    pub fn open(song: &Song) -> Result<Reader, String> {
        match &song.sound {
            Sound::Own(path) => crate::mine::FileReader::open(path).map(|r| Reader::Own(Box::new(r))),
            _ => DiscReader::open(song).map(Reader::Disc),
        }
    }

    /// Frames a second.
    pub fn rate(&self) -> u32 {
        match self {
            Reader::Disc(r) => r.rate,
            Reader::Own(r) => r.rate(),
        }
    }

    /// Adds the next frames to `out`; false: these were the last.
    pub fn read(&mut self, out: &mut Vec<[i16; 2]>) -> Result<bool, String> {
        match self {
            Reader::Disc(r) => r.read(out),
            Reader::Own(r) => r.read(out),
        }
    }
}

/// A song of an install being read.
pub struct DiscReader {
    o: Arc<Ovol>,
    file: File,
    /// The next byte to read, and the byte after the song.
    at: usize,
    end: usize,
    /// Read and not decoded yet.
    kept: Vec<u8>,
    rate: u32,
    how: How,
}

enum How {
    Xa { sides: xa::Xa, turn: u32 },
    Ads { sides: [adpcm::Decoder; 2], turn: usize },
}

impl DiscReader {
    fn open(song: &Song) -> Result<DiscReader, String> {
        let shared = |f: &File| Ovol::shared(&f.root).map_err(|e| format!("{}: {e}", f.root.display()));
        match &song.sound {
            Sound::None | Sound::Own(_) => Err("no sound".into()),
            Sound::Xa { file, start, end } => {
                let o = shared(file)?;
                let place = |sector: u32| XA_HEAD + sector as usize * SECTOR;
                let head = file.bytes(&o, place(*start), SECTOR_HEAD)?;
                let coding = head.get(3).and_then(|c| xa::Coding::of(*c)).ok_or("its sound is not 4-bit stereo")?;
                let how = How::Xa { sides: xa::Xa::default(), turn: 0 };
                let (at, end) = (place(*start), place(*end));
                Ok(DiscReader { o, file: file.clone(), at, end, kept: Vec::new(), rate: coding.rate, how })
            }
            Sound::Ads { file } => {
                let o = shared(file)?;
                let h = AdsHead::of(&file.bytes(&o, 0, 64)?)?;
                let how = How::Ads { sides: Default::default(), turn: h.turn };
                let end = h.body.saturating_add(h.bytes);
                Ok(DiscReader { o, file: file.clone(), at: h.body, end, kept: Vec::new(), rate: h.rate, how })
            }
        }
    }

    /// Adds the next frames to `out`; false: these were the last.
    fn read(&mut self, out: &mut Vec<[i16; 2]>) -> Result<bool, String> {
        // (up to where the next stored chunk begins)
        let to = ((self.at / PIECE + 1) * PIECE).min(self.end);
        let b = self.file.bytes(&self.o, self.at, to.saturating_sub(self.at))?;
        let more = self.at + b.len() < self.end && !b.is_empty();
        self.at += b.len();
        self.kept.extend_from_slice(&b);
        let done = match &mut self.how {
            How::Xa { sides, turn } => {
                let sectors = self.kept.as_chunks::<SECTOR>().0;
                for s in sectors {
                    if *turn == 0 && s[2] & HAS_SOUND != 0 {
                        sides.sector(&s[SECTOR_HEAD..SECTOR_HEAD + xa::SOUND_BYTES], out);
                    }
                    *turn = (*turn + 1) % TURNS;
                }
                sectors.len() * SECTOR
            }
            How::Ads { sides, turn } => {
                let pairs = self.kept.chunks_exact(2 * *turn);
                let n = pairs.len();
                for p in pairs {
                    let at = out.len();
                    out.resize(at + *turn / adpcm::FRAME_BYTES * adpcm::SAMPLES_PER_FRAME, [0; 2]);
                    for (side, half) in p.chunks_exact(*turn).enumerate() {
                        let samples = half.as_chunks::<{ adpcm::FRAME_BYTES }>().0.iter().flat_map(|f| sides[side].frame(f));
                        for (o, v) in out[at..].iter_mut().zip(samples) {
                            o[side] = v;
                        }
                    }
                }
                n * 2 * *turn
            }
        };
        self.kept.drain(..done);
        Ok(more)
    }
}

#[cfg(test)]
mod tests;
