//! GT2's 2D art as a [`Ui2d`] record: the race HUD's sprites and tach dials, the seven sprite fonts the race
//! and its menus draw with, and the GT Mode menu fonts, read from the disc's own files in place. Nothing is redrawn;
//! every texel and palette is the disc's.
//!
//! | Image | File | Size (texels) | Palettes |
//! |---|---|---|---|
//! | 0 `font/racefont.dat` | a raw 128 x 256 halfword VRAM block (loaded at (384, 0): pages 6 and 7, 4-bit) | 512 x 256 | the four CLUTs in its row 0 (halfwords 0, 16, 32, 48) |
//! | 1 `arcade/arc_font.tim` | its image block, the same 128 x 256 layout | 512 x 256 | the four CLUTs in its row 0 |
//! | 2 `arcade/game_status_files.gz` TIM 0 | the HUD art (loaded at (512, 0), page 8) | 256 x 234 | 24: rows 228..233, four a row (halfwords 0, 16, 32, 48) |
//! | 3..12 the same file's TIMs 1..10 | the tach dials, 6..18 thousand rpm | 80 x 80 | 0: TIM 0's CLUT the face sprite draws with; 1: the TIM's own CLUT (not drawn by GT2) |
//! | 13 `arcade/gtmode_font.tim` | the GT Mode menu font sheet (loaded at (640, 0), page 10) | 256 x 247 | 8: rows 245 and 246, four a row |
//!
//! * **Race fonts** (`race-small`, `race-medium`, `race-large`): the executable's font descriptors 0x80092E1C /
//!   0x80092E28 / 0x80092E34 (u32 glyph table, u32 kerning table, u8 digit cell, u8 base advance); glyph tables
//!   0x800957C0 / 0x80097F54 / 0x8009B6AC, 256 entries of 8 bytes, image descriptors from +0x7FC (resident
//!   `8007DC4C`): image `(g0 >> 6) & 0xFF` (0: none) at descriptor `i + 7`, overlay `(g0 >> 14) & 7` at descriptor
//!   `o`; descriptor: u `d & 0xFF`, v `(d >> 8) & 0xFF`, w `((d >> 16) & 0x1F) x 2`, h `(d >> 21) & 0x3F`, CLUT + `(d
//!   >> 27) & 3`, page + `d >> 29`. Advances with pair kerning as resident `8007DB88`.
//! * **Arc fonts** (`arc-0`..`arc-3`): `/arcade/arc_fontinfo` (u32 count, then per font u32 glyph table and u32
//!   kerning table offsets), the same glyph and kerning formats, base advance 0, digit cells 12, 7, 5, 4 (ovl0
//!   `80047DC0`). Their page and CLUT offsets count from the block's own origin: the race-side sheets draw them with
//!   the base page at the block and the CLUT in its row 0, and `arc_font.tim`'s row 0 holds the same
//!   CLUTs as racefont's.
//! * **GT Mode fonts** (`gtmode-menu`, `gtmode-numeral`): ovl4 metrics (u16 code, s16 x, s16 y, s16 advance) at
//!   `80052084` (0x10B) and `80051FC4` (24), images (u32 uv | CLUT << 16, u32 w | h << 16, u16 page) at
//!   `80051340` and `80051220` (ovl4 `8001F38C`, `8001F520`, `8001F96C`). The lookup
//!   (`8001F210`, `8001F2C8`): a code under 0x100 through a table filled in entry order (a later entry with
//!   the same code wins), a larger code by a binary search over the metrics; a code not found draws entry 0.
//! * **Pieces**: ovl0's sprite tables from 0x8002F5DC (12 bytes: uv | CLUT << 16, u16 w, u16 h, u16 page).
//!
//! A course's map (`/crsmap/<stem>.tim.gz`, drawn 96 x 96 with its own CLUT) is a Ui2d record of its own under the
//! course's content ID ([`minimap`]).

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::origin::Input;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Dial, Font, Glyph, GlyphImage, Kern, Piece, Rect, Ui2d};

use crate::draw::tim::rgba;
use crate::gz;
use crate::program::Build;

/// The title's Ui2d record's content ID.
pub const ID: &str = "gt2-ui2d";
/// Its content file.
pub const FILE: &str = "ui2d.ovf";
/// The overlay container.
pub const OVL: &str = "GT2.OVL";
/// The files the title's record is built from besides the executable, in reading order.
pub const INPUTS: [&str; 6] = [
    OVL,
    "font/racefont.dat",
    "arcade/arc_fontinfo",
    "arcade/arc_font.tim",
    "arcade/game_status_files.gz",
    "arcade/gtmode_font.tim",
];

/// Where the overlays run.
const OVERLAY_BASE: u32 = 0x8001_0000;

fn err(s: impl Into<String>) -> Error {
    Error(s.into())
}

fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b.get(o).copied().unwrap_or(0), b.get(o + 1).copied().unwrap_or(0)])
}

fn le32(b: &[u8], o: usize) -> u32 {
    let mut w = [0u8; 4];
    for (i, x) in w.iter_mut().enumerate() {
        *x = b.get(o + i).copied().unwrap_or(0);
    }
    u32::from_le_bytes(w)
}

/// A program image: bytes at RAM addresses (zeros outside).
struct Ram<'a> {
    bytes: &'a [u8],
    base: u32,
    name: &'static str,
}

impl Ram<'_> {
    fn at(&self, addr: u32, n: usize) -> Result<&[u8], Error> {
        let o = addr.wrapping_sub(self.base) as usize;
        self.bytes
            .get(o..o.saturating_add(n))
            .ok_or_else(|| err(format!("{}: {addr:#010x}+{n:#x} past its end", self.name)))
    }
    /// `n` bytes from `addr`, zeros past the end (tables read the way the game reads them).
    fn padded(&self, addr: u32, n: usize) -> Vec<u8> {
        let o = addr.wrapping_sub(self.base) as usize;
        (0..n)
            .map(|i| self.bytes.get(o.wrapping_add(i)).copied().unwrap_or(0))
            .collect()
    }
    fn u32(&self, addr: u32) -> Result<u32, Error> {
        self.at(addr, 4).map(|b| le32(b, 0))
    }
}

/// The executable's text as RAM (a PS-X EXE: load address at +0x18, text from +0x800).
fn exe_ram(exe: &[u8]) -> Ram<'_> {
    Ram {
        bytes: exe.get(0x800..).unwrap_or_default(),
        base: le32(exe, 0x18),
        name: "the program",
    }
}

/// Overlay `k` of `GT2.OVL` (a table of (u32 offset, u32 size) pairs, each a gzip member), inflated.
pub fn overlay(ovl: &[u8], k: usize) -> Result<Vec<u8>, Error> {
    let (o, n) = (le32(ovl, 8 * k) as usize, le32(ovl, 8 * k + 4) as usize);
    let m = ovl
        .get(o..o.saturating_add(n))
        .ok_or_else(|| err(format!("{OVL}: member {k} past the end")))?;
    gz::gunzip(m).map_err(|e| err(format!("{OVL}: member {k}: {}", e.0)))
}

/// A TIM block: size in halfwords, the halfwords' bytes (its VRAM place is not kept: GT2's loaders choose their
/// own).
struct Block {
    w: u16,
    h: u16,
    bytes: Vec<u8>,
}

/// A TIM's CLUT block (when it has one) and image block, raw. `what` names it in errors.
fn tim_blocks(d: &[u8], o: usize, what: &str) -> Result<(Option<Block>, Block, u32), Error> {
    if le32(d, o) & 0xFF != 0x10 || d.len() < o + 8 {
        return Err(err(format!("{what}: no TIM")));
    }
    let flags = le32(d, o + 4);
    let block = |p: usize| -> Result<(Block, usize), Error> {
        let len = le32(d, p) as usize;
        let (w, h) = (le16(d, p + 8), le16(d, p + 10));
        let n = 2 * usize::from(w) * usize::from(h);
        let bytes = d
            .get(p + 12..p + 12 + n)
            .ok_or_else(|| err(format!("{what}: a TIM block past the end")))?
            .to_vec();
        Ok((Block { w, h, bytes }, p + len.max(12 + n)))
    };
    let mut p = o + 8;
    let clut = if flags & 8 != 0 {
        let (c, next) = block(p)?;
        p = next;
        Some(c)
    } else {
        None
    };
    let (image, _) = block(p)?;
    Ok((clut, image, flags & 7))
}

/// 16 colors from halfword `hx` of row `row` of a block, as palette colors.
fn palette_at(b: &Block, row: u16, hx: u16) -> Result<Vec<[u8; 4]>, Error> {
    if row >= b.h || hx + 16 > b.w {
        return Err(err(format!(
            "a CLUT at ({hx}, {row}) outside a {} x {} block",
            b.w, b.h
        )));
    }
    let o = (usize::from(row) * usize::from(b.w) + usize::from(hx)) * 2;
    Ok((0..16).map(|i| rgba(le16(&b.bytes, o + 2 * i))).collect())
}

/// A 4-bit image block as a palette texture (the block's bytes are the index rows, low nibble first).
fn texture4(name: &str, b: &Block, palettes: Vec<Vec<[u8; 4]>>) -> Texture {
    Texture {
        name: name.to_string(),
        width: u32::from(b.w) * 4,
        height: u32::from(b.h),
        mips: false,
        pixels: Pixels::Palette {
            bits: 4,
            indices: b.bytes.clone(),
            palettes,
        },
    }
}

/// Row 0's four CLUTs (halfwords 0, 16, 32, 48): the font blocks' palettes.
fn row0_palettes(b: &Block) -> Result<Vec<Vec<[u8; 4]>>, Error> {
    (0..4).map(|k| palette_at(b, 0, 16 * k)).collect()
}

/// A sprite font in GT2's racefont format (glyph table with image descriptors at +0x7FC, pair kerning).
struct SpriteFont {
    table: Vec<u8>,
    kern: Vec<u8>,
    base: i32,
}

impl SpriteFont {
    fn g(&self, c: u32) -> (u32, u32) {
        (le32(&self.table, c as usize * 8), le32(&self.table, c as usize * 8 + 4))
    }

    /// Resident `8007DB88`: the advance after `a` with `b` next (0: the end).
    fn advance(&self, a: u32, b: u32) -> i32 {
        let e1 = self.g(a).0 as i32;
        let e2 = self.g(b).1 as i32;
        let v = self.base + (e1 & 0x3F);
        if e1 < 0 {
            return v - ((e1 >> 23) & 0x3F);
        }
        if e2 < 0 {
            return v - ((e2 >> 23) & 0x3F);
        }
        let head = le32(&self.kern, 0);
        let n = ((e2 >> 23) & 0xFF) as usize;
        let mut pos = n * 4;
        if (head >> 16) & 1 != 0 {
            pos += n;
        }
        if (head >> 16) & 2 != 0 {
            pos += n * 2;
        }
        let width = (head >> 16) & 0xFF;
        let q = 4 + (pos >> 3) + ((e1 >> 23) & 0xFF) as usize * (head & 0xFF) as usize;
        let w = le32(&self.kern, q) as i32;
        let mask = if width >= 32 { u32::MAX } else { (1u32 << width) - 1 };
        v - (((w >> (pos & 7)) as u32 & mask) as i32)
    }

    /// The font as a record: every code 0..255, its images in `image`, advances and kerning pairs.
    fn font(&self, name: &str, image: u32, digit_cell: i32, width: u32) -> Result<Font, Error> {
        let rect_of = |d: u32| -> Result<(Rect, u16), Error> {
            let x = (d >> 29) * 256 + (d & 0xFF);
            let w = ((d >> 16) & 0x1F) * 2;
            if x + w > width {
                return Err(err(format!("{name}: a glyph image past its sheet")));
            }
            Ok((
                Rect {
                    x: x as u16,
                    y: ((d >> 8) & 0xFF) as u16,
                    w: w as u16,
                    h: ((d >> 21) & 0x3F) as u16,
                },
                ((d >> 27) & 3) as u16,
            ))
        };
        let desc = |i: u32| le32(&self.table, 0x7FC + 4 * i as usize);
        let mut glyphs = Vec::new();
        let mut kerning = Vec::new();
        for c in 0..256u32 {
            let (g0, g1) = self.g(c);
            let mut images = Vec::new();
            let img = (g0 >> 6) & 0xFF;
            let up = ((g1 >> 6) & 0x3F) as i32;
            if img != 0 {
                let (rect, palette) = rect_of(desc(img + 7))?;
                images.push(GlyphImage {
                    image,
                    palette,
                    rect,
                    x: (g1 & 0x3F) as i32,
                    y: -up,
                });
                let o = (g0 >> 14) & 7;
                if o != 0 {
                    let (rect, palette) = rect_of(desc(o))?;
                    images.push(GlyphImage {
                        image,
                        palette,
                        rect,
                        x: ((g1 >> 12) & 0x3F) as i32,
                        y: -up - ((g1 >> 18) & 0x1F) as i32,
                    });
                }
            }
            // the advance most right-hand neighbors give; the others as kerning pairs (right 0: the end)
            let all: Vec<i32> = (0..256).map(|b| self.advance(c, b)).collect();
            let mut count: BTreeMap<i32, usize> = BTreeMap::new();
            for a in &all {
                *count.entry(*a).or_insert(0) += 1;
            }
            let advance = count.iter().max_by_key(|(a, n)| (**n, -**a)).map_or(0, |(a, _)| *a);
            for (b, a) in all.iter().enumerate() {
                if *a != advance {
                    kerning.push(Kern {
                        left: c,
                        right: b as u32,
                        adjust: a - advance,
                    });
                }
            }
            glyphs.push(Glyph {
                code: c,
                images,
                advance,
                cell_offset: Some(((g0 >> 17) & 0x3F) as i32),
            });
        }
        Ok(Font {
            name: name.to_string(),
            digit_cell: Some(digit_cell as u16),
            glyphs,
            kerning,
            missing: None,
        })
    }
}

/// The racefont fonts from the executable.
fn race_fonts(exe: &Ram, build: Build, image: u32, width: u32) -> Result<Vec<Font>, Error> {
    let mut out = Vec::new();
    for (name, a) in [
        ("race-small", 0x8009_2E1C),
        ("race-medium", 0x8009_2E28),
        ("race-large", 0x8009_2E34),
    ] {
        let d = exe.at(build.exe(a), 12)?;
        let (tab, kern, digit, base) = (le32(d, 0), le32(d, 4), i32::from(d[8]), i32::from(d[9]));
        let first = exe.padded(tab, 0x800);
        let (mut n_img, mut rows) = (0u32, 0u32);
        for c in 0..256 {
            let g0 = le32(&first, 8 * c);
            n_img = n_img.max(((g0 >> 6) & 0xFF) + 8);
            rows = rows.max((g0 >> 23) & 0xFF);
        }
        let table = exe.padded(tab, 0x7FC + 4 * n_img as usize + 4);
        let head = exe.u32(kern)?;
        let kb = exe.padded(kern, 4 + (rows as usize + 1) * (head & 0xFF) as usize + 8);
        out.push(SpriteFont { table, kern: kb, base }.font(name, image, digit, width)?);
    }
    Ok(out)
}

/// The four arc fonts of `/arcade/arc_fontinfo`.
fn arc_fonts(fi: &[u8], image: u32, width: u32) -> Result<Vec<Font>, Error> {
    let mut out = Vec::new();
    for (k, digit) in [12, 7, 5, 4].into_iter().enumerate() {
        let to = le32(fi, 4 + 8 * k) as usize;
        let ko = le32(fi, 8 + 8 * k) as usize;
        let end = if k < 3 {
            le32(fi, 4 + 8 * (k + 1)) as usize
        } else {
            fi.len()
        };
        if !(to < ko && ko <= end && end <= fi.len()) {
            return Err(err(format!("arcade/arc_fontinfo: font {k}: bad offsets")));
        }
        let mut kern = fi[ko..end].to_vec();
        kern.extend_from_slice(&[0; 8]);
        out.push(
            SpriteFont {
                table: fi[to..ko].to_vec(),
                kern,
                base: 0,
            }
            .font(&format!("arc-{k}"), image, digit, width)?,
        );
    }
    Ok(out)
}

/// ovl4 `8001F2C8`'s binary search over the metrics' codes (codes of 0x100 and up); 0 when not found.
fn search(codes: &[u32], c: u32) -> usize {
    let (mut lo, mut hi) = (0usize, codes.len());
    let mut mid = 0;
    for _ in 0..16 {
        mid = (hi + lo) >> 1;
        if codes[mid] == c {
            return mid;
        }
        if lo == mid {
            break;
        }
        if c < codes[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if codes.get(mid) == Some(&c) { mid } else { 0 }
}

/// A GT Mode font: `n` metrics at `metrics` and images at `images` in ovl4, drawn from `image` (the sheet at VRAM
/// (640, 0), palettes rows 245 and 246); `search_big`: codes of 0x100 and up found by the binary search (the menu
/// font), else every code is looked up by its low byte (the numerals).
fn gtmode_font(
    ovl4: &Ram,
    name: &str,
    (metrics, images, n): (u32, u32, usize),
    image: u32,
    search_big: bool,
) -> Result<Font, Error> {
    let m = ovl4.at(metrics, 8 * n)?;
    let im = ovl4.at(images, 12 * n)?;
    let codes: Vec<u32> = (0..n).map(|i| u32::from(le16(m, 8 * i))).collect();
    // 8001F210: the byte table, filled in entry order
    let mut small = [0usize; 256];
    for (i, &c) in codes.iter().enumerate() {
        if c < 0x100 {
            small[c as usize] = i;
        }
    }
    let lookup = |c: u32| {
        if search_big {
            if c < 0x100 {
                small[c as usize]
            } else {
                search(&codes, c)
            }
        } else {
            small[(c & 0xFF) as usize]
        }
    };
    let mut wanted: Vec<u32> = codes.clone();
    wanted.sort_unstable();
    wanted.dedup();
    let mut glyphs = Vec::new();
    for c in wanted {
        let i = lookup(c);
        let uvc = le32(im, 12 * i);
        let wh = le32(im, 12 * i + 4);
        let page = le16(im, 12 * i + 8);
        if page & 0x1F != 10 {
            return Err(err(format!("{name}: entry {i}: page {page:#x}, not the sheet's (10)")));
        }
        let (cx, cy) = (((uvc >> 16) & 63) * 16, (uvc >> 22) & 511);
        if !(245..=246).contains(&cy) || !(640..704).contains(&cx) {
            return Err(err(format!(
                "{name}: entry {i}: CLUT ({cx}, {cy}) not in the sheet's rows"
            )));
        }
        let palette = ((cy - 245) * 4 + (cx - 640) / 16) as u16;
        glyphs.push(Glyph {
            code: c,
            images: vec![GlyphImage {
                image,
                palette,
                rect: Rect {
                    x: (uvc & 0xFF) as u16,
                    y: ((uvc >> 8) & 0xFF) as u16,
                    w: (wh & 0xFFFF) as u16,
                    h: (wh >> 16) as u16,
                },
                x: i32::from(le16(m, 8 * i + 2) as i16),
                y: i32::from(le16(m, 8 * i + 4) as i16),
            }],
            advance: i32::from(le16(m, 8 * i + 6) as i16),
            cell_offset: None,
        });
    }
    // a code not found draws entry 0 (code 0, which no string draws as itself: it ends a string)
    let missing = glyphs.iter().position(|g| g.code == codes[0]).map(|p| p as u32);
    Ok(Font {
        name: name.to_string(),
        digit_cell: None,
        glyphs,
        kerning: Vec::new(),
        missing,
    })
}

/// ovl0's HUD sprite tables: (name, address, count, names of the entries).
const PIECES: [(&str, u32, &[&str]); 11] = [
    (
        "speed-digit",
        0x8002_F624,
        &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"],
    ),
    ("mph", 0x8002_F6A8, &[""]),
    (
        "digit",
        0x8002_F6B4,
        &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "r", "slash"],
    ),
    ("place", 0x8002_F744, &["1", "2", "3", "4", "5", "6"]),
    ("boost-face", 0x8002_F78C, &[""]),
    ("boost-cap", 0x8002_F798, &[""]),
    ("end-badge", 0x8002_F7A4, &["0", "1"]),
    ("pedal-frame", 0x8002_F7BC, &[""]),
    (
        "tire",
        0x8002_F7C8,
        &["wear-left", "misalign-left", "misalign-right", "wear-right"],
    ),
    ("arrow", 0x8002_F7F8, &["left", "right"]),
    ("face-slot", 0x8002_F5DC, &["0", "1", "2", "3", "4", "5"]),
];

/// A sprite table entry of ovl0: ((u, v), CLUT place, (w, h), page).
type Sprite = ((u16, u16), (u32, u32), (u16, u16), u16);

/// A sprite table entry of ovl0.
fn sprite(ovl0: &Ram, a: u32) -> Result<Sprite, Error> {
    let b = ovl0.at(a, 12)?;
    let uvc = le32(b, 0);
    Ok((
        ((uvc & 0xFF) as u16, ((uvc >> 8) & 0xFF) as u16),
        (((uvc >> 16) & 63) * 16, (uvc >> 22) & 511),
        (le16(b, 4), le16(b, 6)),
        le16(b, 8),
    ))
}

/// The HUD art's piece from a sprite entry: on page 8 (the art at (512, 0)), its CLUT in rows 228..233.
fn hud_piece(ovl0: &Ram, name: String, a: u32, image: u32) -> Result<Piece, Error> {
    let ((u, v), (cx, cy), (w, h), page) = sprite(ovl0, a)?;
    if page & 0x1F != 8 || !(228..234).contains(&cy) || !(512..576).contains(&cx) {
        return Err(err(format!(
            "{name}: page {page:#x}, CLUT ({cx}, {cy}): not the HUD art's"
        )));
    }
    Ok(Piece {
        name,
        image,
        palette: ((cy - 228) * 4 + (cx - 512) / 16) as u16,
        rect: Rect { x: u, y: v, w, h },
    })
}

fn file(disc: &dyn DiscFiles, path: &str) -> Result<Vec<u8>, Error> {
    let d = disc
        .file(path)
        .ok_or_else(|| err(format!("{path}: not in this image")))?;
    gz::maybe_gunzip(d).map_err(|e| err(format!("{path}: {}", e.0)))
}

/// GT2's own 2D art from the disc.
pub fn build(disc: &dyn DiscFiles) -> Result<Ui2d, Error> {
    let (_, exe_bytes, build) = crate::program::read(disc)?;
    let exe = exe_ram(&exe_bytes);
    let ovl = file(disc, OVL)?;
    let ovl0_bytes = overlay(&ovl, 0)?;
    let ovl4_bytes = overlay(&ovl, 4)?;
    let ovl0 = Ram {
        bytes: &ovl0_bytes,
        base: OVERLAY_BASE,
        name: "GT2.OVL overlay 0",
    };
    let ovl4 = Ram {
        bytes: &ovl4_bytes,
        base: OVERLAY_BASE,
        name: "GT2.OVL overlay 4",
    };
    let mut images = Vec::new();

    // 0: racefont.dat, a raw 128 x 256 halfword block
    let rf = file(disc, INPUTS[1])?;
    if rf.len() != 128 * 256 * 2 {
        return Err(err(format!("{}: {} bytes, not 65,536", INPUTS[1], rf.len())));
    }
    let rf = Block {
        w: 128,
        h: 256,
        bytes: rf,
    };
    images.push(texture4(INPUTS[1], &rf, row0_palettes(&rf)?));
    // 1: arc_font.tim's image block
    let arc = file(disc, INPUTS[3])?;
    let (_, arc_img, bits) = tim_blocks(&arc, 0, INPUTS[3])?;
    if bits != 0 || arc_img.w != 128 || arc_img.h != 256 {
        return Err(err(format!("{}: not a 4-bit 128 x 256 block", INPUTS[3])));
    }
    images.push(texture4(INPUTS[3], &arc_img, row0_palettes(&arc_img)?));
    // 2..12: game_status_files: TIM 0 the HUD art, TIMs 1..10 the dials
    let gs = file(disc, INPUTS[4])?;
    let count = le32(&gs, 0) as usize;
    if count != 11 {
        return Err(err(format!("{}: {count} TIMs, not 11", INPUTS[4])));
    }
    let tims = (0..count)
        .map(|i| tim_blocks(&gs, le32(&gs, 4 + 4 * i) as usize, &format!("{} TIM {i}", INPUTS[4])))
        .collect::<Result<Vec<_>, _>>()?;
    let art = &tims[0].1;
    if tims[0].2 != 0 || art.w != 64 || art.h < 234 {
        return Err(err(format!("{} TIM 0: not the 4-bit 64 x 234 HUD art", INPUTS[4])));
    }
    let art_palettes = (0..24)
        .map(|p| palette_at(art, 228 + p / 4, 16 * (p % 4)))
        .collect::<Result<Vec<_>, _>>()?;
    images.push(texture4(&format!("{} TIM 0", INPUTS[4]), art, art_palettes.clone()));
    // the face sprite's CLUT (8002F5DC[0]): the dials are drawn with it
    let ((_, _), (fx, fy), _, _) = sprite(&ovl0, build.overlay(0, 0x8002_F5DC))?;
    let face_palette = art_palettes
        .get(((fy.wrapping_sub(228)) * 4 + (fx.wrapping_sub(512)) / 16) as usize)
        .cloned()
        .ok_or_else(|| err("the tach face's CLUT is not in the HUD art's rows"))?;
    // 8002F814: the dials' full scales (thousand rpm), -1 ended
    let scales = ovl0.at(build.overlay(0, 0x8002_F814), 11)?;
    let mut dials = Vec::new();
    for (k, t) in tims.iter().enumerate().skip(1) {
        let (clut, img, bits) = t;
        let s = scales[k - 1] as i8;
        if bits != &0 || s <= 0 {
            return Err(err(format!("{} TIM {k}: not a 4-bit dial", INPUTS[4])));
        }
        let mut palettes = vec![face_palette.clone()];
        if let Some(c) = clut {
            palettes.push(palette_at(c, 0, 0)?);
        }
        let tex = texture4(&format!("{} TIM {k}", INPUTS[4]), img, palettes);
        dials.push(Dial {
            full_scale_rpm: s as u32 * 1000,
            image: images.len() as u32,
            palette: 0,
            rect: Rect {
                x: 0,
                y: 0,
                w: tex.width as u16,
                h: tex.height as u16,
            },
        });
        images.push(tex);
    }
    // 13: gtmode_font.tim, CLUTs in its rows 245 and 246
    let gm = file(disc, INPUTS[5])?;
    let (_, gm_img, bits) = tim_blocks(&gm, 0, INPUTS[5])?;
    if bits != 0 || gm_img.w != 64 || gm_img.h < 247 {
        return Err(err(format!("{}: not the 4-bit 64 x 247 sheet", INPUTS[5])));
    }
    let gm_palettes = (0..8)
        .map(|p| palette_at(&gm_img, 245 + p / 4, 16 * (p % 4)))
        .collect::<Result<Vec<_>, _>>()?;
    let gm_index = images.len() as u32;
    images.push(texture4(INPUTS[5], &gm_img, gm_palettes));

    let mut fonts = race_fonts(&exe, build, 0, images[0].width)?;
    fonts.extend(arc_fonts(&file(disc, INPUTS[2])?, 1, images[1].width)?);
    fonts.push(gtmode_font(
        &ovl4,
        "gtmode-menu",
        (build.overlay(4, 0x8005_2084), build.overlay(4, 0x8005_1340), 0x10B),
        gm_index,
        true,
    )?);
    fonts.push(gtmode_font(
        &ovl4,
        "gtmode-numeral",
        (build.overlay(4, 0x8005_1FC4), build.overlay(4, 0x8005_1220), 24),
        gm_index,
        false,
    )?);

    let mut pieces = Vec::new();
    for (base, a, names) in PIECES {
        for (k, n) in names.iter().enumerate() {
            let name = if n.is_empty() {
                base.to_string()
            } else {
                format!("{base}-{n}")
            };
            pieces.push(hud_piece(&ovl0, name, build.overlay(0, a) + 12 * k as u32, 2)?);
        }
    }
    pieces.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Ui2d {
        id: ID.to_string(),
        images,
        fonts,
        pieces,
        dials,
    })
}

/// The inputs of [`build`], by name, for its origin.
pub fn inputs(disc: &dyn DiscFiles) -> Result<Vec<Input>, Error> {
    Ok(std::iter::once(crate::program::name(disc)?)
        .chain(INPUTS.iter().map(|n| n.to_string()))
        .map(|name| Input { name, sha: None })
        .collect())
}

/// The map file of course `stem`.
pub fn minimap_path(stem: &str) -> String {
    format!("crsmap/{stem}.tim.gz")
}

/// Course `stem`'s map as a Ui2d record keyed by the course's content ID (`id`): one image (the TIM's image with
/// its own CLUT, which GT2 loads to (368, 508)) and the piece `minimap` over all of it. None: the disc has no map
/// for the course.
pub fn minimap(disc: &dyn DiscFiles, stem: &str, id: &str) -> Result<Option<Ui2d>, Error> {
    let path = minimap_path(stem);
    if disc.size(&path).is_none() {
        return Ok(None);
    }
    let d = file(disc, &path)?;
    let (clut, img, bits) = tim_blocks(&d, 0, &path)?;
    let clut = clut.ok_or_else(|| err(format!("{path}: no CLUT")))?;
    if bits != 0 {
        return Err(err(format!("{path}: not 4-bit")));
    }
    let tex = texture4(&path, &img, vec![palette_at(&clut, 0, 0)?]);
    let rect = Rect {
        x: 0,
        y: 0,
        w: tex.width as u16,
        h: tex.height as u16,
    };
    Ok(Some(Ui2d {
        id: id.to_string(),
        images: vec![tex],
        fonts: Vec::new(),
        pieces: vec![Piece {
            name: "minimap".into(),
            image: 0,
            palette: 0,
            rect,
        }],
        dials: Vec::new(),
    }))
}
