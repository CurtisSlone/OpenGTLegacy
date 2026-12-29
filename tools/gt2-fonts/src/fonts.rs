//! GT2's fonts as the game stores them: the resident sprite fonts (racefont in the executable, the arcade fonts
//! in `arcade/arc_fontinfo`), ovl4's GT-mode menu and numeral fonts, and ovl0's HUD sprite tables. Each becomes a
//! [`SourceFont`]: glyphs as sprite images placed against a pen on the baseline, advances and pair adjustments as
//! the game computes them.

use crate::Error;
use crate::disc::Sources;

/// One sprite image: where its texels are and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    pub tpage: u16,
    pub clut: u16,
    pub u: u8,
    pub v: u8,
    pub w: u16,
    pub h: u16,
}

/// An image placed against the pen: its top-left at (`x`, `y`) from the pen, y down, the baseline at y = 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub image: Image,
    pub x: i32,
    pub y: i32,
}

/// One glyph of a source font.
#[derive(Clone, Debug)]
pub struct Glyph {
    /// The game's code (a Latin-1 byte, a 16-bit menu code, or a HUD table slot).
    pub code: u32,
    /// The Unicode code point it gets in the OpenType font.
    pub unicode: u32,
    /// A short glyph name (PostScript style).
    pub name: String,
    /// What it shows, for the doc ("A", "1st badge", "per mille").
    pub label: String,
    /// The images, main first, overlay (accent) after.
    pub parts: Vec<Placed>,
    /// The advance without pair adjustment.
    pub advance: i32,
}

/// A font as the game has it.
pub struct SourceFont {
    /// File stem and family name (`GT2 Race`).
    pub family: String,
    pub stem: String,
    /// Where it comes from on the disc.
    pub origin: String,
    pub glyphs: Vec<Glyph>,
    /// Pair adjustments: (left glyph index, right glyph index, delta to the left glyph's advance).
    pub pairs: Vec<(usize, usize, i32)>,
    /// The line height in texels (the em of the OpenType font).
    pub em: i32,
    /// Ascent above the baseline and descent below, in texels.
    pub ascent: i32,
    pub descent: i32,
}

fn u32at(b: &[u8], o: usize) -> Result<u32, Error> {
    b.get(o..o + 4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .ok_or_else(|| Error(format!("table read at +0x{o:X} runs off its end")))
}

fn u16at(b: &[u8], o: usize) -> Result<u16, Error> {
    b.get(o..o + 2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .ok_or_else(|| Error(format!("table read at +0x{o:X} runs off its end")))
}

fn s32(v: u32) -> i32 {
    v as i32
}

/// A resident sprite font: 256 glyph entries of 8 bytes, image descriptors at +0x7FC (1..7 overlays, main images
/// at index + 7), and its class kerning table.
pub struct SprFont {
    table: Vec<u8>,
    kern: Vec<u8>,
    pub base: i32,
    tpage: u16,
    clut: u16,
}

impl SprFont {
    fn g(&self, c: u8) -> Result<(u32, u32), Error> {
        let o = usize::from(c) * 8;
        Ok((u32at(&self.table, o)?, u32at(&self.table, o + 4)?))
    }

    fn desc(&self, i: u32) -> Result<u32, Error> {
        u32at(&self.table, 0x7FC + 4 * i as usize)
    }

    fn image(&self, d: u32) -> Image {
        Image {
            tpage: self.tpage + (d >> 29) as u16,
            clut: self.clut + ((d >> 27) & 3) as u16,
            u: (d & 0xFF) as u8,
            v: ((d >> 8) & 0xFF) as u8,
            w: (((d >> 16) & 0x1F) << 1) as u16,
            h: ((d >> 21) & 0x3F) as u16,
        }
    }

    /// The game's advance from glyph `a` to glyph `b` (resident `8007DB88` font_advance).
    pub fn advance(&self, a: u8, b: u8) -> Result<i32, Error> {
        let e1 = s32(self.g(a)?.0);
        let e2 = s32(self.g(b)?.1);
        let v = self.base + (e1 & 0x3F);
        if e1 < 0 {
            return Ok(v - ((e1 >> 23) & 0x3F));
        }
        if e2 < 0 {
            return Ok(v - ((e2 >> 23) & 0x3F));
        }
        let head = u32at(&self.kern, 0)?;
        let n = (e2 >> 23) & 0xFF;
        let mut pos = n * 4;
        if (head >> 16) & 1 != 0 {
            pos += n;
        }
        if (head >> 16) & 2 != 0 {
            pos += n * 2;
        }
        let width = (head >> 16) & 0xFF;
        let q = 4 + (pos >> 3) as usize + ((e1 >> 23) & 0xFF) as usize * (head & 0xFF) as usize;
        let mut w = [0u8; 4];
        for (k, x) in w.iter_mut().enumerate() {
            *x = self.kern.get(q + k).copied().unwrap_or(0);
        }
        let w = i32::from_le_bytes(w);
        let mask = if width >= 32 { -1 } else { (1i32 << width) - 1 };
        Ok(v - ((w >> (pos & 7)) & mask))
    }

    /// The advance of `c` before pair adjustment (a fixed-left glyph's advance is its own whatever follows).
    pub fn plain_advance(&self, c: u8) -> Result<i32, Error> {
        let e1 = s32(self.g(c)?.0);
        let v = self.base + (e1 & 0x3F);
        Ok(if e1 < 0 { v - ((e1 >> 23) & 0x3F) } else { v })
    }

    /// The glyph for code `c` (None: no image).
    pub fn glyph(&self, c: u8) -> Result<Option<Vec<Placed>>, Error> {
        let (g0, g1) = self.g(c)?;
        let img = (g0 >> 6) & 0xFF;
        if img == 0 {
            return Ok(None);
        }
        let dy = ((g1 >> 6) & 0x3F) as i32;
        let mut parts = vec![Placed {
            image: self.image(self.desc(img + 7)?),
            x: (g1 & 0x3F) as i32,
            y: -dy,
        }];
        let o = (g0 >> 14) & 7;
        if o != 0 {
            parts.push(Placed {
                image: self.image(self.desc(o)?),
                x: ((g1 >> 12) & 0x3F) as i32,
                y: -dy - ((g1 >> 18) & 0x1F) as i32,
            });
        }
        Ok(Some(parts))
    }
}

/// The racefont texture's page and CLUT base words (`font/racefont.dat` at (384, 0); its CLUTs on row 0 at x 384..;
/// the glyph descriptors add 0..3 to the CLUT word: the 16-gray ramp at (416, 0) is offset 2).
pub const RACE_TPAGE: u16 = 0x0006;
pub const RACE_CLUT: u16 = 0x0018;
/// Where the arcade fonts' texture sits when the race-side menus draw them, and their CLUT row: the TIM's image at
/// (384, 0) with its three 16-color CLUTs side by side on row 0 (CLUT words 0x18, 0x19, 0x1A).
pub const ARC_TPAGE: u16 = 0x0006;
pub const ARC_CLUT: u16 = 0x0018;

/// A racefont size from the executable (its font record: table, kerning table, digit cell, base advance).
pub fn race_font(src: &Sources, desc: u32) -> Result<SprFont, Error> {
    let d = src.rd(desc, 12, None)?;
    let (tab, kern) = (u32at(d, 0)?, u32at(d, 4)?);
    let base = i32::from(d[9]);
    let t = src.rd(tab, 0x800, None)?;
    let mut n_img = 0;
    let mut rows = 0;
    for c in 0..256 {
        let g0 = u32at(t, 8 * c)?;
        n_img = n_img.max(((g0 >> 6) & 0xFF) + 8);
        rows = rows.max((g0 >> 23) & 0xFF);
    }
    let table = src.rd(tab, 0x7FC + 4 * n_img as usize + 4, None)?.to_vec();
    let head = src.word(kern, None)?;
    let kern = src
        .rd(kern, 4 + (rows as usize + 1) * (head & 0xFF) as usize + 8, None)?
        .to_vec();
    Ok(SprFont {
        table,
        kern,
        base,
        tpage: RACE_TPAGE,
        clut: RACE_CLUT,
    })
}

/// Arcade font `k` (0..3) from `arcade/arc_fontinfo` (u32 count, then {table offset, kerning offset} x 4); digit
/// base advance 0 as ovl0 `80047DC0` sets them.
pub fn arc_font(src: &Sources, k: usize) -> Result<SprFont, Error> {
    let fi = src.vol("arcade/arc_fontinfo")?;
    let to = u32at(fi, 4 + 8 * k)? as usize;
    let ko = u32at(fi, 8 + 8 * k)? as usize;
    let end = if k < 3 {
        u32at(fi, 4 + 8 * (k + 1))? as usize
    } else {
        fi.len()
    };
    let table = fi
        .get(to..ko)
        .ok_or_else(|| Error("arc_fontinfo: table out of range".into()))?;
    let mut kern = fi
        .get(ko..end)
        .ok_or_else(|| Error("arc_fontinfo: kerning out of range".into()))?
        .to_vec();
    kern.extend_from_slice(&[0; 8]);
    Ok(SprFont {
        table: table.to_vec(),
        kern,
        base: 0,
        tpage: ARC_TPAGE,
        clut: ARC_CLUT,
    })
}

/// ovl4's menu font: metrics {u16 code, s16 dx, s16 dy, s16 advance} and images {u32 uv | clut << 16, u32 w | h << 16,
/// u16 tpage, u16 pad}.
pub struct MenuFont {
    pub metrics: Vec<(u16, i16, i16, i16)>,
    pub images: Vec<Image>,
}

/// The GT-mode menu font (0x10B glyphs) and its numeral font (24 glyphs).
pub const MENU: [(&str, u32, u32, usize); 2] = [
    ("menu", 0x8005_2084, 0x8005_1340, 0x10B),
    ("numeral", 0x8005_1FC4, 0x8005_1220, 24),
];

pub fn menu_font(src: &Sources, metrics: u32, images: u32, n: usize) -> Result<MenuFont, Error> {
    let m = src.rd(metrics, 8 * n, Some(4))?;
    let im = src.rd(images, 12 * n, Some(4))?;
    let mut out = MenuFont {
        metrics: Vec::new(),
        images: Vec::new(),
    };
    for i in 0..n {
        let s = |o: usize| -> Result<i16, Error> { Ok(u16at(m, 8 * i + o)? as i16) };
        out.metrics.push((u16at(m, 8 * i)?, s(2)?, s(4)?, s(6)?));
        out.images.push(sprite(im, 12 * i)?);
    }
    Ok(out)
}

/// A 12-byte sprite record {u32 uv | clut << 16, u32 w | h << 16, u16 tpage, u16 pad} at `o`.
pub fn sprite(b: &[u8], o: usize) -> Result<Image, Error> {
    let a = u32at(b, o)?;
    let wh = u32at(b, o + 4)?;
    Ok(Image {
        tpage: u16at(b, o + 8)? & 0x1FF,
        clut: (a >> 16) as u16,
        u: (a & 0xFF) as u8,
        v: ((a >> 8) & 0xFF) as u8,
        w: (wh & 0xFFFF) as u16,
        h: (wh >> 16) as u16,
    })
}

pub fn hud_sprites(src: &Sources, addr: u32, n: usize) -> Result<Vec<Image>, Error> {
    let b = src.rd(addr, 12 * n, Some(0))?;
    (0..n).map(|i| sprite(b, 12 * i)).collect()
}
