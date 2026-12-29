//! The memory cards a player offers for import: the files of the saves
//! folder, told apart by what is in them, and each GT2 save on them read as a garage ([`Import`]). What cannot be used is
//! kept with a reason in plain words ([`Refused`]). Everything is only read.
//!
//! The folder is looked at again while a page shows the offers ([`crate::GameEvent::Cards`], [`Desk`]), on the writer
//! thread; when its files changed the new offers come back as a command, so a recording has them and a replay needs no
//! folder.
//!
//! The containers (public descriptions: psx-spx, "Controllers and Memory Cards", its "Memory Card Images" and "Memory Card
//! Data Format"; the `.vmp` header's magic and the file's size as the Apollo save tool's documentation gives them):
//!
//! | File | Told by | The card or save in it |
//! |---|---|---|
//! | raw card, any extension | 131072 bytes, `MC` first | the file |
//! | DexDrive `.gme` | `123-456-STD` first | a card at 0xF40 |
//! | PSP / PS3 `.vmp` | `00 50 4D 56` first | a card at 0x80 |
//! | Virtual Game Station `.mem` | `VgsM` first | a card at 0x40 |
//! | single save `.mcs` | a directory frame (0x51, its checksum) | the save's blocks at 0x80 |
//! | Action Replay / Xploder `.psx` | a product code first, `SC` at 0x36 | the save's blocks at 0x36 |
//! | raw single save | `SC` first | the file; its name is the save's |

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use super::import::{SaveGarage, from_game, from_slot};
use super::{Garage, Import};
use crate::{GameCommand, GameEvent};

/// A card's size, a block's and a directory frame's.
pub const CARD: usize = 131_072;
const BLOCK: usize = 8192;
const FRAME: usize = 128;

/// No card or save is larger (a card in its largest container).
const MOST_BYTES: u64 = 4 << 20;
/// How many files of the folder are looked at.
const MOST_FILES: usize = 200;

/// The extensions of card and save files: one that cannot be read is shown with its reason. Any other file is only offered
/// when it is one.
const EXTENSIONS: [&str; 15] =
    ["mcr", "mcd", "mc", "mem", "srm", "bin", "ps1", "psm", "ps", "ddf", "gme", "vmp", "mcs", "psx", "psv"];
/// Legacy's slot files.
const SLOT: &str = "gt2s";
/// The game's own files in the same folder, never looked into.
const OURS: [&str; 5] = ["gtls", "gtlr", "gtlg", "bak", "txt"];

const UNKNOWN: &str = "not a memory card the game knows";
const CUT: &str = "the file is not complete";
const NO_SAVE: &str = "no Gran Turismo 2 save on it";
const DAMAGED: &str = "the Gran Turismo 2 save on it is damaged";
const UNOPENED: &str = "the file cannot be opened";

/// Where a GT2 save is from, by its file's product code on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    America,
    Europe,
    Japan,
}

/// GT2's save files: the American one's whole name is known. Of the others the disc serials are (the region's two letters go
/// before them), not the rest of the name.
const AMERICA: &str = "BASCUS-94455GAME";
const EUROPE: [&str; 2] = ["BESCES-02380", "BESCES-12380"];
const JAPAN: [&str; 4] = ["BISCPS-10116", "BISCPS-10117", "BISCPS-91326", "BISCPS-91327"];

impl Region {
    fn of(file: &str) -> Option<Region> {
        let any = |codes: &[&str]| codes.iter().any(|c| file.starts_with(c)) && !file.contains("REPLAY");
        if file.starts_with(AMERICA) {
            Some(Region::America)
        } else if any(&EUROPE) {
            Some(Region::Europe)
        } else if any(&JAPAN) {
            Some(Region::Japan)
        } else {
            None
        }
    }

    fn word(self) -> &'static str {
        match self {
            Region::America => "America",
            Region::Europe => "Europe",
            Region::Japan => "Japan",
        }
    }

    fn unread(self) -> &'static str {
        match self {
            Region::America => DAMAGED,
            Region::Europe => "a European save, which the game cannot read yet",
            Region::Japan => "a Japanese save, which the game cannot read yet",
        }
    }
}

/// Why a file gives nothing: the words the player gets, and what the log gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    pub said: &'static str,
    pub log: String,
}

fn why(said: &'static str) -> Why {
    Why { said, log: String::new() }
}

/// A file that cannot be used, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub name: String,
    pub why: String,
}

/// What the files give: the saves that can be imported, and the files that cannot be used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    pub good: Vec<Import>,
    pub bad: Vec<Refused>,
}

/// A GT2 save as its game wrote it: its blocks in order.
struct Found {
    region: Region,
    file: Result<Vec<u8>, Why>,
}

fn at(b: &[u8], from: usize, n: usize) -> Option<&[u8]> {
    b.get(from..from.checked_add(n)?)
}

/// A name in a directory frame or a header: ASCII up to its zero.
fn name_at(b: &[u8], from: usize) -> String {
    let s = b.get(from..).unwrap_or_default();
    s.iter().take(20).take_while(|c| c.is_ascii_graphic()).map(|c| char::from(*c)).collect()
}

/// The GT2 saves on a raw card.
fn on_card(card: &[u8]) -> Vec<Found> {
    let frame = |k: usize| at(card, FRAME * k, FRAME).unwrap_or(&[0; FRAME]);
    // (a save's first block is marked 0x51; a deleted one's is not)
    let firsts = (1..16).filter(|k| frame(*k)[0] == 0x51);
    firsts
        .filter_map(|k| Some((k, Region::of(&name_at(frame(k), 10))?)))
        .map(|(k, region)| Found { region, file: chain(card, k, &frame) })
        .collect()
}

/// The blocks of the save that begins in block `first`, in the order the directory links them.
fn chain<'a>(card: &[u8], first: usize, frame: &impl Fn(usize) -> &'a [u8]) -> Result<Vec<u8>, Why> {
    let bad = |log: String| Err(Why { said: DAMAGED, log });
    let mut file = Vec::new();
    let mut seen = [false; 16];
    let mut k = first;
    loop {
        if std::mem::replace(&mut seen[k], true) {
            return bad(format!("block {k} is linked twice"));
        }
        file.extend_from_slice(at(card, BLOCK * k, BLOCK).unwrap_or_default());
        match u16::from_le_bytes([frame(k)[8], frame(k)[9]]) {
            0xFFFF => return Ok(file),
            n if n < 15 => k = usize::from(n) + 1,
            n => return bad(format!("block link {n}")),
        }
    }
}

/// The GT2 saves in a file called `name`, in whichever container.
fn open(b: &[u8], name: &str) -> Result<Vec<Found>, Why> {
    let card = |from: usize| -> Result<Vec<Found>, Why> {
        let c = at(b, from, CARD).ok_or_else(|| why(CUT))?;
        if c.starts_with(b"MC") { Ok(on_card(c)) } else { Err(why(UNKNOWN)) }
    };
    let single = |file: &str, from: usize| -> Vec<Found> {
        let blocks = b.get(from..).unwrap_or_default();
        Region::of(file).map(|region| Found { region, file: Ok(blocks.to_vec()) }).into_iter().collect()
    };
    let saves = if b.starts_with(b"123-456-STD") {
        card(0xF40)?
    } else if b.starts_with(&[0, b'P', b'M', b'V']) {
        card(0x80)?
    } else if b.starts_with(b"VgsM") {
        card(0x40)?
    } else if b.starts_with(b"MC") && b.len() <= CARD {
        card(0)?
    } else if b.len() == CARD {
        // (a card whose first frame was never written: only with a save of the game's own on it)
        Some(on_card(b)).filter(|v| !v.is_empty()).ok_or_else(|| why(UNKNOWN))?
    } else if b.starts_with(&[0x51, 0, 0, 0]) && b.get(..FRAME).is_some_and(|f| f.iter().fold(0, |x, c| x ^ c) == 0) {
        single(&name_at(b, 10), FRAME)
    } else if b.starts_with(b"SC") {
        single(&name.to_ascii_uppercase(), 0)
    } else if at(b, 0x36, 2) == Some(b"SC") && ["BA", "BE", "BI"].iter().any(|c| b.starts_with(c.as_bytes())) {
        single(&name_at(b, 0), 0x36)
    } else {
        return Err(why(UNKNOWN));
    };
    if saves.is_empty() { Err(why(NO_SAVE)) } else { Ok(saves) }
}

/// The American GT2 save in the file `b` called `name`, or legacy's slot file: what [`SaveGarage::read`] gives.
pub(super) fn save_in(b: &[u8], name: &str) -> Result<SaveGarage, String> {
    if b.starts_with(b"GT2S") {
        return from_slot(b);
    }
    let text = |w: Why| if w.log.is_empty() { w.said.to_string() } else { format!("{} ({})", w.said, w.log) };
    let saves = open(b, name).map_err(text)?;
    let s = saves.into_iter().find(|s| s.region == Region::America).ok_or(NO_SAVE)?;
    from_game(&s.file.map_err(text)?)
}

/// Which of these car codes the installed GT2 has (asked only for a save of another region).
type Has<'a> = &'a dyn Fn(&[u32]) -> bool;

/// A save of `region` as a garage. Nothing says that another region's save is laid out as the American one, so one is taken
/// only when it cannot be anything else: the checksum is right at the American save's end, and everything read is what it
/// must be, each car one of the installed GT2's.
fn garage_of(f: Found, has: Has<'_>) -> Result<SaveGarage, Why> {
    let region = f.region;
    let refuse = |log: String| Why { said: region.unread(), log };
    let s = from_game(&f.file?).map_err(refuse)?;
    if region != Region::America {
        let codes: Vec<u32> = s.cars.iter().flat_map(|c| [c.car, c.body]).collect();
        let credits = s.credits.is_some_and(|c| (0..=99_999_999).contains(&c));
        if codes.is_empty() || !credits || s.current.is_none() {
            return Err(refuse("its garage is not where the American save has it".into()));
        }
        if !has(&codes) {
            return Err(refuse("it has cars the installed Gran Turismo 2 does not have".into()));
        }
    }
    Ok(s)
}

/// What the file `b` called `name` gives: its saves, or why none. Two saves on one card are told apart by their region.
fn offers_in(b: &[u8], name: &str, has: Has<'_>) -> Result<Vec<Import>, Why> {
    let import = |name: String, s: SaveGarage| Import { name, garage: Garage::from_save(&s), credits: s.credits };
    if b.starts_with(b"GT2S") {
        let s = from_slot(b).map_err(|log| Why { said: "the save in it is damaged", log })?;
        return Ok(vec![import(name.into(), s)]);
    }
    let mut good = Vec::new();
    let mut first = None;
    for f in open(b, name)? {
        let region = f.region;
        match garage_of(f, has) {
            Ok(s) => good.push((region, s)),
            Err(w) => first = first.or(Some(w)),
        }
    }
    let one = good.len() == 1;
    let named = |r: Region| if one { name.to_string() } else { format!("{name} ({})", r.word()) };
    match first {
        Some(w) if good.is_empty() => Err(w),
        _ => Ok(good.into_iter().map(|(r, s)| import(named(r), s)).collect()),
    }
}

/// The file at `p`, no more of it than a card file can be.
pub(super) fn bytes_of(p: &Path) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut b = Vec::new();
    f.take(MOST_BYTES + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
    if b.len() as u64 > MOST_BYTES { Err("too large for a memory card".into()) } else { Ok(b) }
}

pub(super) fn name_of(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The files there are to look at, with their sizes and times: the same list, the same offers.
pub type Listing = Vec<(PathBuf, u64, Option<SystemTime>)>;

/// Where the cards are: a folder, and files named one by one (shown whatever they are).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub dir: Option<PathBuf>,
    pub files: Vec<PathBuf>,
    /// The installs, for the cars another region's save may have.
    pub roots: Vec<PathBuf>,
    /// The files as they were when the session's offers were read.
    pub listing: Listing,
}

impl Place {
    /// The files as they are now.
    pub fn look(&self) -> Listing {
        let facts = |p: PathBuf| match std::fs::metadata(&p) {
            Ok(m) => (p, m.len(), m.modified().ok()),
            Err(_) => (p, 0, None),
        };
        let rd = self.dir.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path());
        let mut v: Vec<PathBuf> = rd.filter(|p| !OURS.contains(&ending(p).as_str()) && p.is_file()).collect();
        v.sort();
        v.truncate(MOST_FILES);
        for f in &self.files {
            if !v.contains(f) {
                v.push(f.clone());
            }
        }
        v.into_iter().map(facts).collect()
    }

    /// Reads the files of `list`; each one that is or should be a card gets a line in the log.
    pub fn read(&self, list: &Listing, log: fn(&str)) -> Offers {
        let has = |codes: &[u32]| {
            let cars: Vec<_> = codes
                .iter()
                .map(|c| (crate::race_draw::car_id(*c).unwrap_or_default(), None, false, 0))
                .collect();
            menu::garage::rows_of(&self.roots, &cars).iter().all(|r| r.root.is_some())
        };
        let mut o = Offers::default();
        for (p, len, _) in list {
            let (end, name) = (ending(p), name_of(p));
            let meant = self.files.contains(p) || end == SLOT || EXTENSIONS.contains(&end.as_str());
            if !meant && *len > MOST_BYTES {
                continue;
            }
            let got = match bytes_of(p) {
                Ok(b) if b.starts_with(b"GT2S") && !meant => continue,
                Ok(b) => offers_in(&b, &name, &has),
                Err(e) if *len > MOST_BYTES => Err(Why { said: UNKNOWN, log: e }),
                Err(e) => Err(Why { said: UNOPENED, log: e }),
            };
            match got {
                Ok(v) => {
                    for i in v {
                        log(&format!("garage: import offer {}: {} cars, {}", p.display(), i.garage.cars.len(), i.name));
                        o.good.push(i);
                    }
                }
                Err(w) if !meant && w.said == UNKNOWN => {}
                Err(w) => {
                    let more = if w.log.is_empty() { String::new() } else { format!(" ({})", w.log) };
                    log(&format!("garage: {} cannot be imported: {}{more}", p.display(), w.said));
                    o.bad.push(Refused { name, why: w.said.into() });
                }
            }
        }
        o
    }
}

fn ending(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

impl Offers {
    /// One word a save or a file, for a recording's line: `+NAME:CREDITS:GARAGE` or `-NAME:WHY`, names, reasons and garages
    /// in hex.
    pub fn words(&self) -> String {
        use super::file::{encode, hex};
        let good = self.good.iter().map(|i| {
            let credits = i.credits.map_or("-".to_string(), |c| c.to_string());
            format!("+{}:{credits}:{}", hex(i.name.as_bytes()), hex(&encode(&i.garage)))
        });
        let bad = self.bad.iter().map(|r| format!("-{}:{}", hex(r.name.as_bytes()), hex(r.why.as_bytes())));
        good.chain(bad).collect::<Vec<_>>().join(" ")
    }

    pub fn parse(words: &str) -> Result<Offers, String> {
        use super::file::{decode, unhex};
        let text = |h: &str| unhex(h).and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()));
        let mut o = Offers::default();
        for w in words.split_whitespace() {
            let bad = || "a card's word is not +NAME:CREDITS:GARAGE or -NAME:WHY".to_string();
            let parts: Vec<&str> = w.get(1..).ok_or_else(bad)?.split(':').collect();
            match (w.as_bytes()[0], &parts[..]) {
                (b'+', [name, credits, garage]) => o.good.push(Import {
                    name: text(name)?,
                    garage: decode(&unhex(garage)?)?,
                    credits: if *credits == "-" { None } else { Some(credits.parse().map_err(|_| bad())?) },
                }),
                (b'-', [name, why]) => o.bad.push(Refused { name: text(name)?, why: text(why)? }),
                _ => return Err(bad()),
            }
        }
        Ok(o)
    }
}

/// The files as the desk saw them last, kept as long as the program runs (a career begun in between starts a new game).
#[derive(Clone, Debug, Default)]
pub struct Seen(Arc<Mutex<State>>);

#[derive(Debug, Default)]
struct State {
    /// None: as the session's [`Place::listing`].
    listing: Option<Listing>,
    /// What was read last may not have reached the game.
    again: bool,
}

impl Seen {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An answer may have been dropped: the next look reads the files whatever they are.
    pub fn forget(&self) {
        self.lock().again = true;
    }
}

/// Looks at the cards again when a page that shows them asks (an observer of the game's events), on the writer thread.
#[derive(Clone)]
pub struct Desk {
    pub place: Place,
    pub log: fn(&str),
    pub done: super::careers::Done,
}

impl Desk {
    /// The offers, when the files are not as they were at the last look.
    fn news(&self) -> Option<Offers> {
        let now = self.place.look();
        {
            let mut s = self.done.seen.lock();
            if !s.again && *s.listing.as_ref().unwrap_or(&self.place.listing) == now {
                return None;
            }
            (s.listing, s.again) = (Some(now.clone()), false);
        }
        Some(self.place.read(&now, self.log))
    }
}

impl engine_core::Observer<GameEvent> for Desk {
    fn observe(&mut self, e: &GameEvent) {
        if *e != GameEvent::Cards {
            return;
        }
        let d = self.clone();
        engine_storage::writer::run(crate::files::OTHER, move || {
            if let Some(o) = d.news() {
                d.done.put([GameCommand::Cards(Box::new(o))]);
            }
        });
    }
}

#[cfg(test)]
pub(crate) mod tests;
