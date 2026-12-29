//! Every picture on a GT2 disc by a stable id, with its RGBA pixels: the catalog the menu art can pick from.
//! Read in place from the disc; nothing is redrawn.
//!
//! **Ids.** `<file>#<n>` is image `n` of a disc file named by its exact disc path (`carlogo/a-a7rl--.tim#0`,
//! `crsmap/2p_autumn.tim.gz#0`, `crsobj/akasaka.trp.gz#17`). An image with more than one CLUT to choose from has one
//! id per CLUT, `<file>#<n>.clut<k>` (`arcade/arc_key_config.tim#0.clut3`). Three archives have short names:
//! `commonpic#<k>` (picture k of `gtmenu/commonpic.dat`, drawn from its cells as ovl4 draws a page's picture),
//! `page#<k>` (page k of `gtmenu/usa/gtmenudat.dat`, picture and labels composed as [`crate::menuart`] composes
//! them) and `course_map#<k>` (entry k of `arcade/course_mapinfo`, a GT-ZIP packed map in `arcade/course_map`).
//! Numbers are decimal.
//!
//! **Images per file**: one TIM (`*.tim`, `*.tim.gz`); an offset table of TIMs (`arcade/arc_carlogo`,
//! `arcade/game_status_files.gz`: u32 count, count u32 offsets); gzip members back to back, one TIM each
//! (`arcade/arc_topmenu`, `arcade/arc_topmenu_usa`); a `GT-ARC` (`crstim.arc`); the board pack `.crstims.tsd.gz`
//! (16-byte head, the board sets, 5 default boards then the boards of each type at the type's stride, ovl0
//! `80027574`); a course or sky pack (`crsobj/*.trp.gz`, `bgsobj/*.bsp.gz`: u32 count, TIMs padded to 4 bytes); a raw
//! VRAM block (`font/racefont.dat` 128 x 256 halfwords, `gtmenu/<lang>/iconimg.dat.gz` 64 x 256).
//!
//! **CLUTs** ([`Clut`]): a TIM's own CLUT block (`file`; one id per 16- or 256-color row); places the code is known
//! to use (`known`: racefont and arc_font row 0, gtmode_font rows 245 and 246, the HUD art rows 228 to 233 and the
//! tach face's CLUT, as [`crate::ui2d`]; iconimg: every CLUT the language's page sprites name, ovl4 `800220B4`);
//! CLUT rows at the bottom of a 4-bit sheet that has no CLUT block (`sheet`: a row whose every 16-color group is
//! zero or all colors with bit 15 set; which sprite uses which is not traced); `open`: no loader or CLUT found, the
//! best candidate is used (the TIM's own block, or a gray ramp). A texel of color 0x0000 is clear, every other
//! opaque (the STP bit is ignored), as [`crate::menuart`] draws pages.
//!
//! Errors are values: a file that does not read is left out of [`catalog`] and named in its `problems`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use ovol::format::Error;
use title_disc::disc::DiscFiles;

use crate::draw::tim::{self, Tim};
use crate::gz;
use crate::menuart::{self, Archive};

/// commonpic's short name.
pub const COMMONPIC: &str = "commonpic";
/// The US pages' short name.
pub const PAGE: &str = "page";
/// The Arcade course maps' short name.
pub const COURSE_MAP: &str = "course_map";
const COURSE_MAP_FILE: &str = "arcade/course_map";
const COURSE_MAP_INFO: &str = "arcade/course_mapinfo";
/// The inflated size of every course map (the constant ovl2 `800179F8` passes to resident `80083C1C`).
const COURSE_MAP_SIZE: usize = 18_864;
/// The menu archive's language folders, US first.
pub const LANGS: [&str; 5] = ["usa", "fra", "ger", "ita", "spa"];
/// The composed page and picture size.
const PAGE_W: u32 = 512;
const PAGE_H: u32 = 504;

fn err(s: impl Into<String>) -> Error {
    Error(s.into())
}

fn le16(b: &[u8], o: usize) -> Result<u16, Error> {
    b.get(o..o + 2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .ok_or_else(|| err(format!("short read at {o:#x}")))
}

fn le32(b: &[u8], o: usize) -> Result<u32, Error> {
    b.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| err(format!("short read at {o:#x}")))
}

/// A picture's pixels: RGBA rows, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Whether the game loads a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loaded {
    Yes,
    No,
    Unknown,
}

impl Loaded {
    pub fn as_str(self) -> &'static str {
        match self {
            Loaded::Yes => "yes",
            Loaded::No => "no",
            Loaded::Unknown => "unknown",
        }
    }
}

/// Where a picture's colors come from (module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clut {
    /// No CLUT: 16-bit texels, or a picture composed from cells that pick their own CLUTs.
    Direct,
    /// The TIM's own CLUT block.
    File,
    /// A place the game's code is known to use.
    Known,
    /// A CLUT row of the sheet itself; which sprite uses it is not traced.
    Sheet,
    /// Not known: the best candidate.
    Open,
}

impl Clut {
    pub fn as_str(self) -> &'static str {
        match self {
            Clut::Direct => "direct",
            Clut::File => "file",
            Clut::Known => "known",
            Clut::Sheet => "sheet",
            Clut::Open => "open",
        }
    }
}

/// One picture in the catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its id (module docs).
    pub id: String,
    /// The disc file it is read from.
    pub source: String,
    /// The folder the export puts it in.
    pub group: String,
    pub width: u32,
    pub height: u32,
    /// Bits per texel as stored (4, 8, 16).
    pub bits: u8,
    /// How many CLUTs the image has to choose from (0: none).
    pub cluts: u32,
    /// Where this entry's colors come from.
    pub clut: Clut,
    pub loaded: Loaded,
    pub notes: String,
}

/// Every picture on a disc, and the files that did not read.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub entries: Vec<Entry>,
    pub problems: Vec<String>,
}

impl Catalog {
    /// The entry with id `id`.
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

/// An id's parts: file (or short name), image number, CLUT number.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Id<'a> {
    file: &'a str,
    n: usize,
    clut: Option<usize>,
}

fn parse_id(id: &str) -> Result<Id<'_>, Error> {
    let bad = || err(format!("{id:?}: not a picture id (<file>#<n> or <file>#<n>.clut<k>)"));
    let (file, member) = id.rsplit_once('#').ok_or_else(bad)?;
    let (n, clut) = match member.split_once(".clut") {
        Some((n, k)) => (n, Some(k.parse::<usize>().map_err(|_| bad())?)),
        None => (member, None),
    };
    if file.is_empty() || n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    Ok(Id {
        file,
        n: n.parse().map_err(|_| bad())?,
        clut,
    })
}

fn make_id(file: &str, n: usize, clut: Option<usize>) -> String {
    match clut {
        Some(k) => format!("{file}#{n}.clut{k}"),
        None => format!("{file}#{n}"),
    }
}

/// The disc file picture `id` is read from.
pub fn source_of(id: &str) -> Result<String, Error> {
    let p = parse_id(id)?;
    Ok(match p.file {
        COMMONPIC => menuart::PICTURES.to_string(),
        PAGE => menuart::PAGES.to_string(),
        COURSE_MAP => COURSE_MAP_FILE.to_string(),
        f => f.to_string(),
    })
}

/// How a file holds its images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pack {
    Single,
    Indexed,
    Members,
    Arc,
    Tsd,
    Trp,
    RaceFont,
    IconImg,
}

fn pack_of(path: &str) -> Option<Pack> {
    let stem = path.strip_suffix(".gz").unwrap_or(path);
    Some(match stem {
        "font/racefont.dat" => Pack::RaceFont,
        "arcade/arc_carlogo" | "arcade/game_status_files" => Pack::Indexed,
        "arcade/arc_topmenu" | "arcade/arc_topmenu_usa" => Pack::Members,
        "crstim.arc" => Pack::Arc,
        ".crstims.tsd" => Pack::Tsd,
        s if s.starts_with("gtmenu/") && s.ends_with("/iconimg.dat") => Pack::IconImg,
        s if s.ends_with(".trp") || s.ends_with(".bsp") => Pack::Trp,
        s if s.ends_with(".tim") => Pack::Single,
        _ => return None,
    })
}

/// A raw 4-bit VRAM block `w` halfwords wide as a TIM with no CLUT.
fn raw_tim(d: &[u8], w: u16) -> Result<Tim, Error> {
    let n = d.len() / 2;
    let h = n / usize::from(w);
    if h == 0 || !n.is_multiple_of(usize::from(w)) {
        return Err(err(format!("{} bytes: not a block {w} halfwords wide", d.len())));
    }
    let halfwords: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let indices = halfwords
        .iter()
        .flat_map(|hw| (0..4).map(move |k| ((hw >> (4 * k)) & 15) as u8))
        .collect();
    Ok(Tim {
        bpp: 4,
        width: u32::from(w) * 4,
        height: h as u32,
        indices,
        clut: None,
        clut_width: 0,
        halfwords,
        block_width: w,
        end: d.len(),
    })
}

/// The board pack's TIM offsets and the board numbers no set places (ovl0 `80027574`; the board id 19 is skipped).
fn tsd_layout(d: &[u8]) -> Result<(Vec<usize>, BTreeSet<usize>), Error> {
    let (words, sets) = (usize::from(le16(d, 0)?), usize::from(le16(d, 2)?));
    let counts = (0..5)
        .map(|t| le16(d, 4 + 2 * t).map(usize::from))
        .collect::<Result<Vec<_>, _>>()?;
    let set_len = 16 + 4 * words;
    let mut never: BTreeSet<usize> = (0..words).collect();
    for s in 0..sets {
        let o = 16 + s * set_len;
        let mut nineteen = BTreeSet::new();
        for i in 0..words {
            if le16(d, o + 16 + 4 * i + 2)? == 19 {
                nineteen.insert(i);
            }
        }
        never = never.intersection(&nineteen).copied().collect();
    }
    // ovl0 8002F550[t]: each type's stride
    const STRIDES: [usize; 5] = [0x640, 0x840, 0x5E0, 0x4C0, 0x640];
    let mut o = 16 + sets * set_len;
    let mut offsets = Vec::new();
    for s in STRIDES {
        offsets.push(o);
        o += s;
    }
    for (t, s) in STRIDES.iter().enumerate() {
        for _ in 0..counts[t] {
            offsets.push(o);
            o += s;
        }
    }
    // board i (counted after the five defaults) is image 5 + i
    Ok((offsets, never.into_iter().map(|i| i + 5).collect()))
}

/// The images of a file of kind `pack` (`raw` as stored on the disc).
fn tims_of(pack: Pack, raw: Vec<u8>) -> Result<Vec<Tim>, Error> {
    if pack == Pack::Members {
        return gz::gunzip_members(&raw)?
            .iter()
            .enumerate()
            .map(|(i, m)| tim::parse(m, 0).map_err(|e| err(format!("member {i}: {}", e.0))))
            .collect();
    }
    let d = gz::maybe_gunzip(raw)?;
    match pack {
        Pack::Single => Ok(vec![tim::parse(&d, 0)?]),
        Pack::Indexed => {
            let n = le32(&d, 0)? as usize;
            if n > 4096 {
                return Err(err(format!("{n} images in the offset table")));
            }
            (0..n).map(|i| tim::parse(&d, le32(&d, 4 + 4 * i)? as usize)).collect()
        }
        Pack::Arc => tim::gt_arc(&d),
        Pack::Tsd => tsd_layout(&d)?.0.into_iter().map(|o| tim::parse(&d, o)).collect(),
        Pack::Trp => {
            let n = le32(&d, 0)? as usize;
            if n > 4096 {
                return Err(err(format!("{n} TIMs")));
            }
            let mut o = 4;
            let mut out = Vec::with_capacity(n);
            for _ in 0..n {
                let t = tim::parse(&d, o)?;
                o = (t.end + 3) & !3;
                out.push(t);
            }
            Ok(out)
        }
        Pack::RaceFont => Ok(vec![raw_tim(&d, 128)?]),
        Pack::IconImg => Ok(vec![raw_tim(&d, 64)?]),
        Pack::Members => Err(err("gzip members read above")),
    }
}

/// The 16 colors at halfword `hx` of row `row` of a TIM's image block.
fn row_clut(t: &Tim, row: usize, hx: usize) -> Result<Vec<u16>, Error> {
    let w = usize::from(t.block_width);
    if hx + 16 > w || row >= t.height as usize {
        return Err(err(format!("a CLUT at ({hx}, {row}) outside a {w}-halfword block")));
    }
    Ok(t.halfwords[row * w + hx..row * w + hx + 16].to_vec())
}

/// The CLUT rows at the bottom of a 4-bit sheet with no CLUT block: (first CLUT row, the CLUTs). None: no such row.
fn sheet_cluts(t: &Tim) -> Option<(usize, Vec<Vec<u16>>)> {
    let w = usize::from(t.block_width);
    if t.bpp != 4 || w < 16 || !w.is_multiple_of(16) {
        return None;
    }
    let groups = |r: usize| (0..w / 16).map(move |g| r * w + 16 * g);
    let clut_row = |r: usize| {
        let mut any = false;
        for o in groups(r) {
            let g = &t.halfwords[o..o + 16];
            if g.iter().all(|&c| c == 0) {
                continue;
            }
            if !g.iter().all(|&c| c == 0 || c & 0x8000 != 0) {
                return false;
            }
            any = true;
        }
        any
    };
    let h = t.height as usize;
    let mut first = h;
    while first > 0 && clut_row(first - 1) {
        first -= 1;
    }
    if first == h || first == 0 {
        return None;
    }
    let mut cluts = Vec::new();
    for r in first..h {
        for o in groups(r) {
            let g = &t.halfwords[o..o + 16];
            if g.iter().any(|&c| c != 0) {
                cluts.push(g.to_vec());
            }
        }
    }
    Some((first, cluts))
}

/// A texel color as RGBA: 0x0000 clear, every other opaque.
fn rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    if c == 0 {
        [0, 0, 0, 0]
    } else {
        [e(c), e(c >> 5), e(c >> 10), 255]
    }
}

/// The first `height` rows of `t` through `clut` (None: a gray ramp, or the texels' own colors at 16 bits).
fn render(t: &Tim, clut: Option<&[u16]>, height: u32) -> Result<Picture, Error> {
    let h = height.min(t.height) as usize;
    let rgba_px: Vec<u8> = match t.bpp {
        4 | 8 => {
            let w = t.width as usize;
            let n = if t.bpp == 4 { 16 } else { 256 };
            let pal: Vec<[u8; 4]> = match clut {
                Some(c) => (0..n).map(|i| rgba(c.get(i).copied().unwrap_or(0))).collect(),
                None => (0..n)
                    .map(|i| {
                        let g = (i * 255 / (n - 1)) as u8;
                        [g, g, g, 255]
                    })
                    .collect(),
            };
            t.indices
                .get(..w * h)
                .ok_or_else(|| err("short image block"))?
                .iter()
                .flat_map(|&i| pal[usize::from(i)])
                .collect()
        }
        16 => {
            let w = usize::from(t.block_width);
            t.halfwords
                .get(..w * h)
                .ok_or_else(|| err("short image block"))?
                .iter()
                .flat_map(|&c| rgba(c))
                .collect()
        }
        b => return Err(err(format!("{b}-bit TIMs are not read"))),
    };
    Ok(Picture {
        width: t.width,
        height: h as u32,
        rgba: rgba_px,
    })
}

/// An image's CLUT choices: (colors, where from), the rows shown, and a note.
struct Pal {
    list: Vec<(Vec<u16>, Clut)>,
    height: u32,
    note: String,
}

/// What a language's pages name: their commonpic pictures and the CLUTs their iconimg sprites use (row, halfword
/// in the block).
#[derive(Default)]
struct LangInfo {
    pictures: BTreeSet<u32>,
    icon_cluts: BTreeSet<(usize, usize)>,
}

/// Reads pictures by id from a disc, keeping the last file's images.
pub struct Pictures<'a> {
    disc: &'a dyn DiscFiles,
    last: RefCell<Option<(String, Rc<Vec<Tim>>)>>,
    langs: RefCell<BTreeMap<String, Rc<LangInfo>>>,
    usa: RefCell<Option<Rc<Archive<'a>>>>,
}

/// Picture `id` read from `disc` (for many pictures, keep one [`Pictures`]).
pub fn picture(disc: &dyn DiscFiles, id: &str) -> Result<Picture, Error> {
    Pictures::new(disc).picture(id)
}

impl<'a> Pictures<'a> {
    pub fn new(disc: &'a dyn DiscFiles) -> Pictures<'a> {
        Pictures {
            disc,
            last: RefCell::new(None),
            langs: RefCell::new(BTreeMap::new()),
            usa: RefCell::new(None),
        }
    }

    fn usa(&self) -> Result<Rc<Archive<'a>>, Error> {
        if let Some(a) = self.usa.borrow().as_ref() {
            return Ok(a.clone());
        }
        let a = Rc::new(Archive::open(self.disc, "usa")?);
        *self.usa.borrow_mut() = Some(a.clone());
        Ok(a)
    }

    /// The images of disc file `path`.
    fn tims(&self, path: &str) -> Result<Rc<Vec<Tim>>, Error> {
        if let Some((p, t)) = self.last.borrow().as_ref()
            && p == path
        {
            return Ok(t.clone());
        }
        let pack = pack_of(path).ok_or_else(|| err(format!("{path}: not a picture file")))?;
        let raw = self
            .disc
            .file(path)
            .ok_or_else(|| err(format!("{path}: not in this image")))?;
        let t = Rc::new(tims_of(pack, raw).map_err(|e| err(format!("{path}: {}", e.0)))?);
        *self.last.borrow_mut() = Some((path.to_string(), t.clone()));
        Ok(t)
    }

    /// What language `lang`'s pages name (every page walked once).
    fn lang(&self, lang: &str) -> Result<Rc<LangInfo>, Error> {
        if let Some(i) = self.langs.borrow().get(lang) {
            return Ok(i.clone());
        }
        let a = Archive::open(self.disc, lang)?;
        let mut info = LangInfo::default();
        for k in 0..a.page_count() {
            let parts = menuart::page_parts(&a.page(k)?, k)?;
            info.pictures.insert(parts.picture);
            for s in &parts.sprites {
                let (tpage, c) = (u16::from_le_bytes([s[8], s[9]]), u16::from_le_bytes([s[10], s[11]]));
                let (tx, ty) = (usize::from(tpage & 15) * 64, usize::from((tpage >> 4) & 1) * 256);
                let (cx, cy) = (usize::from(c & 63) * 16, usize::from(c >> 6));
                // iconimg is at (704, 0), 64 x 256 (ovl4 80020EB8)
                if (tx, ty) == (704, 0) && (704..768).contains(&cx) && cy < 256 {
                    info.icon_cluts.insert((cy, cx - 704));
                }
            }
        }
        let info = Rc::new(info);
        self.langs.borrow_mut().insert(lang.to_string(), info.clone());
        Ok(info)
    }

    /// The tach face's CLUT (ovl0's sprite table `8002F5DC`, entry 0: its CLUT word), in the HUD art (image 0 of
    /// `game_status_files`, loaded at (512, 0)).
    fn face_clut(&self, hud: &Tim) -> Result<Vec<u16>, Error> {
        let ovl = self
            .disc
            .file(crate::ui2d::OVL)
            .ok_or_else(|| err(format!("{}: not in this image", crate::ui2d::OVL)))?;
        let ovl0 = crate::ui2d::overlay(&ovl, 0)?;
        let at = crate::program::read(self.disc)?.2.overlay(0, 0x8002_F5DC) - 0x8001_0000;
        let c = (le32(&ovl0, at as usize)? >> 16) as usize;
        let (cx, cy) = ((c & 63) * 16, c >> 6);
        row_clut(hud, cy, cx.wrapping_sub(512))
    }

    /// Image `n` of `path`'s CLUT choices.
    fn palettes(&self, path: &str, n: usize, t: &Tim) -> Result<Pal, Error> {
        let stem = path.strip_suffix(".gz").unwrap_or(path);
        let full = |list, note: &str| Pal {
            list,
            height: t.height,
            note: note.to_string(),
        };
        let known_rows = |rows: std::ops::Range<usize>, per_row: usize| -> Result<Vec<(Vec<u16>, Clut)>, Error> {
            let mut v = Vec::new();
            for r in rows {
                for k in 0..per_row {
                    v.push((row_clut(t, r, 16 * k)?, Clut::Known));
                }
            }
            Ok(v)
        };
        if t.bpp >= 16 {
            return Ok(full(Vec::new(), ""));
        }
        match (stem, n) {
            ("font/racefont.dat", 0) => {
                return Ok(full(known_rows(0..1, 4)?, "CLUTs in row 0 (as ui2d.rs)"));
            }
            ("arcade/arc_font.tim", 0) => {
                let mut list = known_rows(0..1, 4)?;
                if let Some(c) = &t.clut {
                    list.extend(c.chunks(16).map(|g| (g.to_vec(), Clut::Open)));
                }
                return Ok(full(
                    list,
                    "CLUTs 0-3 in row 0 (as ui2d.rs); 4-6 the TIM's own block, not proved read",
                ));
            }
            ("arcade/gtmode_font.tim", 0) => {
                return Ok(Pal {
                    list: known_rows(245..247, 4)?,
                    height: 245,
                    note: "CLUTs in rows 245 and 246 (as ui2d.rs)".into(),
                });
            }
            ("arcade/game_status_files", 0) => {
                return Ok(Pal {
                    list: known_rows(228..234, 4)?,
                    height: 228,
                    note: "the HUD art; CLUTs in rows 228 to 233 (as ui2d.rs)".into(),
                });
            }
            ("arcade/game_status_files", k) => {
                let hud = self.tims(path)?.first().cloned().ok_or_else(|| err("no HUD art"))?;
                let mut list = vec![(self.face_clut(&hud)?, Clut::Known)];
                if let Some(c) = &t.clut {
                    list.push((c.get(..16).unwrap_or(c).to_vec(), Clut::File));
                }
                return Ok(full(
                    list,
                    &format!(
                        "tach dial {k}; CLUT 0 the face sprite's (drawn by GT2), CLUT 1 the TIM's own (not drawn)"
                    ),
                ));
            }
            _ => {}
        }
        if pack_of(path) == Some(Pack::IconImg) {
            let lang = path.split('/').nth(1).unwrap_or("usa");
            let info = self.lang(lang)?;
            let list = info
                .icon_cluts
                .iter()
                .map(|&(r, hx)| Ok((row_clut(t, r, hx)?, Clut::Known)))
                .collect::<Result<Vec<_>, Error>>()?;
            // the rows from the first CLUT down are not shown
            let height = info.icon_cluts.iter().map(|&(r, _)| r as u32).min().unwrap_or(t.height);
            return Ok(Pal {
                list,
                height,
                note: "every CLUT the language's page sprites name (ovl4 800220B4)".into(),
            });
        }
        let n_colors = if t.bpp == 4 { 16 } else { 256 };
        if let Some(c) = &t.clut {
            let open = matches!(stem, "arcade/title_arcade_jp.tim" | "arcade/title_arcade_us.tim");
            let state = if open { Clut::Open } else { Clut::File };
            let list = c.chunks(n_colors).map(|g| (g.to_vec(), state)).collect();
            let note = if open {
                "the TIM's own CLUT"
            } else if pack_of(path) == Some(Pack::Trp) {
                "the TIM's own CLUT; the course's faces may draw it with others"
            } else {
                ""
            };
            return Ok(full(list, note));
        }
        if let Some((first, cluts)) = sheet_cluts(t) {
            return Ok(Pal {
                list: cluts.into_iter().map(|c| (c, Clut::Sheet)).collect(),
                height: first as u32,
                note: format!("CLUTs from the sheet's rows {first} to {}", t.height - 1),
            });
        }
        Ok(full(Vec::new(), "no CLUT found: a gray ramp"))
    }

    /// Picture `id`.
    pub fn picture(&self, id: &str) -> Result<Picture, Error> {
        let p = parse_id(id)?;
        let whole = |c: Option<usize>| {
            if c.is_some() {
                Err(err(format!("{id}: this picture has no CLUT choice")))
            } else {
                Ok(())
            }
        };
        match p.file {
            COMMONPIC => {
                whole(p.clut)?;
                let rgba = self.usa()?.compose_picture(p.n)?;
                Ok(Picture {
                    width: PAGE_W,
                    height: PAGE_H,
                    rgba,
                })
            }
            PAGE => {
                whole(p.clut)?;
                let (t, _) = self.usa()?.compose(p.n)?;
                match t.pixels {
                    ovol::models::records::texture::Pixels::Rgba8(rgba) => Ok(Picture {
                        width: t.width,
                        height: t.height,
                        rgba,
                    }),
                    _ => Err(err(format!("{id}: not RGBA"))),
                }
            }
            COURSE_MAP => {
                whole(p.clut)?;
                let (t, _) = self.course_map(p.n)?;
                render(&t, t.clut.as_deref(), t.height)
            }
            path => {
                let tims = self.tims(path)?;
                let t = tims
                    .get(p.n)
                    .ok_or_else(|| err(format!("{id}: {path} has {} images", tims.len())))?;
                let pal = self.palettes(path, p.n, t)?;
                let clut = match (pal.list.len(), p.clut) {
                    (0, None) => None,
                    (1, None) => Some(pal.list[0].0.as_slice()),
                    (n, Some(k)) if n > 1 && k < n => Some(pal.list[k].0.as_slice()),
                    (n, _) => {
                        return Err(err(format!(
                            "{id}: {n} CLUTs ({})",
                            if n > 1 { "name one: .clut<k>" } else { "no .clut suffix" }
                        )));
                    }
                };
                render(t, clut, pal.height).map_err(|e| err(format!("{id}: {}", e.0)))
            }
        }
    }

    /// Course map `k`: its TIM and course name.
    pub(crate) fn course_map(&self, k: usize) -> Result<(Tim, String), Error> {
        let info = self
            .disc
            .file(COURSE_MAP_INFO)
            .ok_or_else(|| err(format!("{COURSE_MAP_INFO}: not in this image")))?;
        let n = le32(&info, 0)? as usize;
        if k >= n {
            return Err(err(format!("{COURSE_MAP_INFO}: {n} maps, no map {k}")));
        }
        let e = 4 + 16 * k;
        let (size, sector, name_at) = (le32(&info, e + 4)?, le32(&info, e + 8)?, le32(&info, e + 12)? as usize);
        let name = info
            .get(name_at..)
            .and_then(|r| r.split(|&b| b == 0).next())
            .map(|b| String::from_utf8_lossy(b).to_string())
            .unwrap_or_default();
        let raw = self
            .disc
            .range(COURSE_MAP_FILE, u64::from(sector) * 2048, size as usize)
            .filter(|d| d.len() == size as usize)
            .ok_or_else(|| err(format!("{COURSE_MAP_FILE}: map {k} past the end")))?;
        if raw.get(..10) != Some(b"@(#)GT-ZIP".as_slice()) {
            return Err(err(format!("{COURSE_MAP_FILE}: map {k}: no GT-ZIP tag")));
        }
        let out = gt_zip(&raw[16..], COURSE_MAP_SIZE).map_err(|e| err(format!("course map {k}: {}", e.0)))?;
        Ok((tim::parse(&out, 0)?, name))
    }

    /// The whole catalog. Every language's pages are walked (for commonpic's load flags and iconimg's CLUTs).
    pub fn catalog(&self) -> Catalog {
        let mut c = Catalog::default();
        self.commonpic_entries(&mut c);
        self.page_entries(&mut c);
        self.course_map_entries(&mut c);
        for path in self.disc.paths() {
            if pack_of(&path).is_some()
                && let Err(e) = self.file_entries(&path, &mut c)
            {
                c.problems.push(format!("{path}: {}", e.0));
            }
        }
        c
    }

    fn commonpic_entries(&self, c: &mut Catalog) {
        let a = match self.usa() {
            Ok(a) => a,
            Err(e) => return c.problems.push(format!("{COMMONPIC}: {}", e.0)),
        };
        let mut usa = BTreeSet::new();
        let mut pal = BTreeSet::new();
        for lang in LANGS {
            match self.lang(lang) {
                Ok(i) if lang == "usa" => usa.extend(i.pictures.iter().copied()),
                Ok(i) => pal.extend(i.pictures.iter().copied()),
                Err(e) => c.problems.push(format!("gtmenu/{lang}: {}", e.0)),
            }
        }
        for k in 0..a.picture_count() {
            let (loaded, notes) = if usa.contains(&(k as u32)) {
                (Loaded::Yes, "named by a US page")
            } else if pal.contains(&(k as u32)) {
                (Loaded::Unknown, "named only by PAL-language pages")
            } else {
                (Loaded::No, "named by no page")
            };
            c.entries.push(Entry {
                id: make_id(COMMONPIC, k, None),
                source: menuart::PICTURES.into(),
                group: COMMONPIC.into(),
                width: PAGE_W,
                height: PAGE_H,
                bits: 8,
                cluts: 16,
                clut: Clut::Known,
                loaded,
                notes: format!("{notes}; cells pick their CLUTs"),
            });
        }
    }

    fn page_entries(&self, c: &mut Catalog) {
        let a = match self.usa() {
            Ok(a) => a,
            Err(e) => return c.problems.push(format!("{PAGE}: {}", e.0)),
        };
        for k in 0..a.page_count() {
            c.entries.push(Entry {
                id: make_id(PAGE, k, None),
                source: menuart::PAGES.into(),
                group: PAGE.into(),
                width: PAGE_W,
                height: PAGE_H,
                bits: 8,
                cluts: 0,
                clut: Clut::Known,
                loaded: Loaded::Unknown,
                notes: format!(
                    "page {k:#x}: its picture and labels composed; which pages the menus reach is not traced"
                ),
            });
        }
    }

    fn course_map_entries(&self, c: &mut Catalog) {
        let Some(info) = self.disc.file(COURSE_MAP_INFO) else {
            return;
        };
        let n = le32(&info, 0).unwrap_or(0) as usize;
        for k in 0..n.min(4096) {
            match self.course_map(k) {
                Ok((t, name)) => c.entries.push(Entry {
                    id: make_id(COURSE_MAP, k, None),
                    source: COURSE_MAP_FILE.into(),
                    group: COURSE_MAP.into(),
                    width: t.width,
                    height: t.height,
                    bits: t.bpp as u8,
                    cluts: u32::from(t.clut.is_some()),
                    clut: Clut::File,
                    loaded: Loaded::Yes,
                    notes: format!("{name}; GT-ZIP packed (ovl2 80017CFC)"),
                }),
                Err(e) => c.problems.push(format!("{COURSE_MAP}#{k}: {}", e.0)),
            }
        }
    }

    fn file_entries(&self, path: &str, c: &mut Catalog) -> Result<(), Error> {
        let tims = self.tims(path)?;
        let never = if pack_of(path) == Some(Pack::Tsd) {
            let d = gz::maybe_gunzip(self.disc.file(path).unwrap_or_default())?;
            tsd_layout(&d)?.1
        } else {
            BTreeSet::new()
        };
        let group = match path.split_once('/') {
            Some((g, _)) => g.to_string(),
            None => "root".to_string(),
        };
        for (n, t) in tims.iter().enumerate() {
            let pal = match self.palettes(path, n, t) {
                Ok(p) => p,
                Err(e) => {
                    c.problems.push(format!("{}: {}", make_id(path, n, None), e.0));
                    continue;
                }
            };
            let (mut loaded, mut why) = loaded(path);
            if never.contains(&n) {
                (loaded, why) = (Loaded::No, "board id 19 in every set: never placed or uploaded");
            }
            let mut notes = pal.note.clone();
            if !why.is_empty() {
                if !notes.is_empty() {
                    notes.push_str("; ");
                }
                notes.push_str(why);
            }
            let cluts = pal.list.len() as u32;
            let mut push = |clut: Option<usize>, state: Clut| {
                c.entries.push(Entry {
                    id: make_id(path, n, clut),
                    source: path.to_string(),
                    group: group.clone(),
                    width: t.width,
                    height: pal.height,
                    bits: t.bpp as u8,
                    cluts,
                    clut: state,
                    loaded,
                    notes: notes.clone(),
                })
            };
            match pal.list.len() {
                0 if t.bpp >= 16 => push(None, Clut::Direct),
                0 => push(None, Clut::Open),
                1 => push(None, pal.list[0].1),
                _ => {
                    for (k, (_, s)) in pal.list.iter().enumerate() {
                        push(Some(k), *s);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Whether the game loads the images of `path`, and why.
fn loaded(path: &str) -> (Loaded, &'static str) {
    let stem = path.strip_suffix(".gz").unwrap_or(path);
    let name = stem.rsplit('/').next().unwrap_or(stem);
    if stem.starts_with("carlogo/") {
        return (
            Loaded::Unknown,
            "a car's logo is loaded by its table entry; which files the entries name is not enumerated",
        );
    }
    if stem.starts_with("gtmenu/") {
        return if stem.starts_with("gtmenu/usa/") {
            (Loaded::Yes, "")
        } else {
            (
                Loaded::Unknown,
                "a PAL language's file; the US title's language choice is not traced",
            )
        };
    }
    match name {
        "arc_panels.tim" | "topmenu_panels.tim" | "title_arcade.tim" | "title_gtmode.tim" | "arc_topmenu"
        | "arc_topmenu_usa" => return (Loaded::No, "no slot-table path: never loaded"),
        "title_arcade_jp.tim" | "title_arcade_us.tim" => return (Loaded::Unknown, "no loader found"),
        _ => {}
    }
    let lang = ["_jp.", "_fr.", "_gr.", "_it.", "_sp.", "_uk."];
    if stem.starts_with("arcade/") && lang.iter().any(|l| name.contains(l)) {
        return (
            Loaded::Unknown,
            "loaded for another language; the US title's language choice is not traced",
        );
    }
    (Loaded::Yes, "")
}

/// GT-ZIP (resident `80083C1C`): a flag byte before each 8 items, bit 0 first; 0 a literal byte, 1 a copy of
/// (byte + 3) bytes from (distance + 1) back, distance one byte, or with bit 7 set 15 bits over two bytes.
pub fn gt_zip(src: &[u8], size: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(size);
    let mut i = 0;
    let byte = |i: usize| {
        src.get(i)
            .copied()
            .ok_or_else(|| err(format!("GT-ZIP: runs past its input at {i}")))
    };
    while out.len() < size {
        let flags = byte(i)?;
        i += 1;
        for b in 0..8 {
            if out.len() >= size {
                break;
            }
            if flags >> b & 1 == 0 {
                out.push(byte(i)?);
                i += 1;
                continue;
            }
            let len = usize::from(byte(i)?) + 3;
            let d0 = byte(i + 1)?;
            let dist = if d0 & 0x80 != 0 {
                i += 3;
                (usize::from(d0 & 0x7F) << 8 | usize::from(byte(i - 1)?)) + 1
            } else {
                i += 2;
                usize::from(d0) + 1
            };
            if dist > out.len() {
                return Err(err(format!("GT-ZIP: a copy from {dist} back at {}", out.len())));
            }
            for _ in 0..len {
                out.push(out[out.len() - dist]);
            }
        }
    }
    out.truncate(size);
    Ok(out)
}

#[cfg(test)]
mod tests;
