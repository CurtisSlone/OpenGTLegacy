//! GT1's menu art as a [`Ui2d`] record: `gt1-menu` in `menu.ovf`, read from the disc's `MENU_IMG.ARC` in
//! place. Nothing is redrawn; every texel and palette is the disc's.
//!
//! `MENU_IMG.ARC` is a plain `@(#)GT-ARC` of six language members (0 US English, 1 PAL English, 2 French, 3 German,
//! 4 Italian, 5 Spanish); each member is an LZ `@(#)GT-ARC` of 1,043 entries whose names are `MENU_RAW.ARC` entry 1
//! (one name a line, entry k = line k). Entries 0 to 205 are the same bytes in every member (the logos, entry 171
//! `system.tim`); entries 206 on are the menu's help pages ("slides"), a `@(#)GT-ARC` of seven parts: a 16-color
//! CLUT, then six 4-bit tiles of one 640 x 480 picture ((0, 0) 256 x 256, (256, 0) 256 x 256, (512, 0) 128 x 256,
//! (0, 256) 256 x 224, (256, 256) 256 x 224, (512, 256) 128 x 224).
//!
//! The record holds member 0 (US English) only:
//!
//! * `system.tim`'s TIMs (entry 171), one image each with every CLUT row of the TIM as a palette (the Ui2d PS1 rule:
//!   0x0000 clear, STP 128, else 255); TIMs 0 to 2 are the B, A and International A badges (48 x 32);
//! * the slides the roles use, each a 4-bit 640 x 480 palette image with its one CLUT, stored opaque (a full-screen
//!   picture; GT1 draws it over nothing).

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::origin::Input;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Piece, Rect, Ui2d, menu_id};

use crate::draw::model::arc_entry;
use crate::rows::arc;

/// The archive.
pub const ARC: &str = "MENU_IMG.ARC";
/// The archive of entry names.
pub const NAMES: &str = "MENU_RAW.ARC";
/// The files the record is built from.
pub const INPUTS: [&str; 2] = [ARC, NAMES];
/// The `system.tim` entry.
const SYSTEM: usize = 171;
/// The first slide entry.
const FIRST_SLIDE: usize = 206;

/// The record's content ID.
pub fn id() -> String {
    menu_id("gt1")
}

/// The license badges: role, `system.tim` TIM number (48 x 32 each).
const BADGES: [(&str, usize); 3] = [("license.b", 0), ("license.a", 1), ("license.ia", 2)];

/// The tile pictures: role, slide name, rectangle of the 640 x 480 page (the page's own content, its top bar, icon
/// column and bottom bar left out where the role's picture sits inside them).
const TILES: [(&str, &str, Rect); 10] = [
    ("tile.license_center", "license", r(72, 40, 568, 340)),
    ("tile.events", "gtf", r(256, 36, 384, 366)),
    ("tile.machine_test", "test", r(72, 40, 568, 340)),
    ("tile.mt_400", "test-400", r(0, 0, 640, 400)),
    ("tile.mt_1000", "test-1000", r(0, 0, 640, 400)),
    ("tile.mt_max", "test-max", r(0, 0, 640, 400)),
    ("tile.home", "home", r(72, 40, 568, 340)),
    ("tile.garage", "home", r(72, 40, 568, 340)),
    ("tile.map", "map", r(0, 0, 640, 480)),
    ("tile.dealerships", "map", r(0, 0, 640, 480)),
];

const fn r(x: u16, y: u16, w: u16, h: u16) -> Rect {
    Rect { x, y, w, h }
}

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

/// A PS1 color as RGBA8 by the Ui2d rule: 0x0000 clear, the STP bit 128, every other color opaque.
fn sprite_rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    let a = if c == 0 {
        0
    } else if c & 0x8000 != 0 {
        128
    } else {
        255
    };
    [e(c), e(c >> 5), e(c >> 10), a]
}

/// A PS1 color drawn full screen: opaque.
fn opaque_rgba(c: u16) -> [u8; 4] {
    let [r, g, b, _] = sprite_rgba(c);
    [r, g, b, 255]
}

/// The palette TIMs back to back in `d`, as textures named `name/k` (every CLUT row a palette).
fn tims(d: &[u8], name: &str) -> Result<Vec<Texture>, Error> {
    let mut out = Vec::new();
    let mut p = 0;
    while p + 8 <= d.len() && le32(d, p)? == 0x10 {
        let flags = le32(d, p + 4)?;
        let bits: u8 = match flags & 7 {
            0 => 4,
            1 => 8,
            m => return Err(err(format!("{name} TIM {}: mode {m}, not a palette TIM", out.len()))),
        };
        let mut q = p + 8;
        let mut palettes = Vec::new();
        if flags & 8 != 0 {
            let len = le32(d, q)? as usize;
            let (cw, ch) = (usize::from(le16(d, q + 8)?), usize::from(le16(d, q + 10)?));
            let n = if bits == 4 { 16 } else { 256 };
            let colors = (0..cw * ch)
                .map(|i| le16(d, q + 12 + 2 * i))
                .collect::<Result<Vec<_>, _>>()?;
            for row in colors.chunks(n) {
                let mut pal: Vec<[u8; 4]> = row.iter().map(|&c| sprite_rgba(c)).collect();
                pal.resize(n, [0; 4]);
                palettes.push(pal);
            }
            q += len.max(12);
        }
        if palettes.is_empty() {
            return Err(err(format!("{name} TIM {}: no CLUT", out.len())));
        }
        let len = le32(d, q)? as usize;
        let (w, h) = (usize::from(le16(d, q + 8)?), usize::from(le16(d, q + 10)?));
        let indices = d
            .get(q + 12..q + 12 + 2 * w * h)
            .ok_or_else(|| err(format!("{name} TIM {}: image past the end", out.len())))?
            .to_vec();
        out.push(Texture {
            name: format!("{name}/{}", out.len()),
            width: (w * 2 * 8 / usize::from(bits)) as u32,
            height: h as u32,
            mips: false,
            pixels: Pixels::Palette {
                bits,
                indices,
                palettes,
            },
        });
        p = q + len.max(12);
    }
    Ok(out)
}

/// The tiles of a slide (its parts 1 to 6) and where each goes: (x, y, w, h) in texels.
const SLIDE_TILES: [(usize, usize, usize, usize); 6] = [
    (0, 0, 256, 256),
    (256, 0, 256, 256),
    (512, 0, 128, 256),
    (0, 256, 256, 224),
    (256, 256, 256, 224),
    (512, 256, 128, 224),
];

/// A slide entry as a 4-bit 640 x 480 palette image (one opaque palette).
fn slide(entry: &[u8], name: &str) -> Result<Texture, Error> {
    let parts = arc(entry).map_err(|e| err(format!("slide {name}: {}", e.0)))?;
    let [clut, tiles @ ..] = parts.as_slice() else {
        return Err(err(format!("slide {name}: empty")));
    };
    if tiles.len() != SLIDE_TILES.len() {
        return Err(err(format!("slide {name}: {} parts, not 7", parts.len())));
    }
    let palette = (0..16)
        .map(|i| le16(clut, 2 * i).map(opaque_rgba))
        .collect::<Result<Vec<_>, _>>()?;
    let stride = 640 / 2;
    let mut indices = vec![0u8; stride * 480];
    for (t, &(x, y, w, h)) in tiles.iter().zip(&SLIDE_TILES) {
        if t.len() != w * h / 2 {
            return Err(err(format!(
                "slide {name}: a tile of {} bytes, not {}",
                t.len(),
                w * h / 2
            )));
        }
        for (row, src) in t.chunks(w / 2).enumerate() {
            let o = (y + row) * stride + x / 2;
            indices[o..o + w / 2].copy_from_slice(src);
        }
    }
    Ok(Texture {
        name: format!("{ARC}/0/{name}"),
        width: 640,
        height: 480,
        mips: false,
        pixels: Pixels::Palette {
            bits: 4,
            indices,
            palettes: vec![palette],
        },
    })
}

/// GT1's menu art from the disc: the license badges and the tile pictures of [`TILES`] (US English).
pub fn build(disc: &dyn DiscFiles) -> Result<Ui2d, Error> {
    let names_arc = disc
        .file(NAMES)
        .ok_or_else(|| err(format!("{NAMES}: not in this image")))?;
    let names_entry = arc_entry(&names_arc, 1)?;
    let names: Vec<String> = String::from_utf8_lossy(&names_entry)
        .split('\n')
        .map(|l| l.trim().rsplit_once('.').map_or(l.trim(), |(s, _)| s).to_string())
        .collect();
    // the archive's member 0 (a plain GT-ARC of members; only member 0 is read)
    let head = disc
        .range(ARC, 0, 0x10 + 12)
        .ok_or_else(|| err(format!("{ARC}: not in this image")))?;
    if head.get(..10) != Some(b"@(#)GT-ARC".as_slice()) {
        return Err(err(format!("{ARC}: not a GT-ARC")));
    }
    let (off, size) = (le32(&head, 0x10)?, le32(&head, 0x18)? as usize);
    let member = disc
        .range(ARC, u64::from(off), size)
        .filter(|m| m.len() == size)
        .ok_or_else(|| err(format!("{ARC}: member 0 past the end")))?;

    // system.tim's badge TIMs only (the rest of it, years, cursor and trophies, no role uses)
    let mut images = tims(&arc_entry(&member, SYSTEM)?, &format!("{ARC}/0/system"))?;
    images.truncate(BADGES.len());
    let mut pieces = Vec::new();
    for (role, k) in BADGES {
        let t = images.get(k).ok_or_else(|| err(format!("system.tim has no TIM {k}")))?;
        pieces.push(Piece {
            name: role.into(),
            image: k as u32,
            palette: 0,
            rect: r(0, 0, t.width as u16, t.height as u16),
        });
    }
    let mut slides: Vec<(&str, u32)> = Vec::new();
    for (role, name, rect) in TILES {
        let image = match slides.iter().find(|(n, _)| *n == name) {
            Some(&(_, i)) => i,
            None => {
                let k = names
                    .iter()
                    .position(|n| n == name)
                    .filter(|&k| k >= FIRST_SLIDE)
                    .ok_or_else(|| err(format!("{NAMES}: no slide {name}")))?;
                images.push(slide(&arc_entry(&member, k)?, name)?);
                let i = (images.len() - 1) as u32;
                slides.push((name, i));
                i
            }
        };
        pieces.push(Piece {
            name: role.into(),
            image,
            palette: 0,
            rect,
        });
    }
    Ok(Ui2d {
        id: id(),
        images,
        fonts: Vec::new(),
        pieces,
        dials: Vec::new(),
    })
}

/// The inputs of [`build`], by name, for its origin.
pub fn inputs() -> Vec<Input> {
    INPUTS
        .iter()
        .map(|n| Input {
            name: n.to_string(),
            sha: None,
        })
        .collect()
}
