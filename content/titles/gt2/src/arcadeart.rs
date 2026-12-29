//! GT2's Arcade Mode art as more pieces of the `gt2-menu` record, for the menu's Arcade window. Nothing is
//! redrawn: each piece is a 4-bit sheet of the disc with the CLUT ovl2's sprite record names, as ovl2 draws it.
//!
//! * **Panels** (`arcade.panel.*`): `arcade/arc_panels_us.tim`, a TIM with no CLUT block, 1280 x 256 texels, loaded at
//!   VRAM (384, 0); its CLUTs are in its own last row. ovl2's 18 sprite records at `8004F518` (12 bytes: u8 u, u8
//!   v, u16 CLUT, u16 w, u16 h, u16 tpage, u16 0) place each row picture: Single Player, 2 player Battle, Bonus
//!   Items, Road Race, Rally, Time Trial, Class S, A, B, C, Rally Car, Easy, Normal, Difficult, Professional, Home
//!   Garage, Guest Garage, Load Guest Garage.
//! * **Makers and badges** (`maker.<id>`, `badge.<layout>`): `arcade/arc_maker.tim` (1024 x 250, loaded at (704, 0),
//!   CLUTs in its rows 246 to 249) and the 52 records after the panels' (`8004F5F0`): 37 maker logos in
//!   alphabetical order (record 18 empty), then 15 badges. A maker byte reaches its logo;
//!   the maker id is the makers' `gt2` code's
//!   ([`crate::names::MakerNames`]). The drive badges are records 42 (FF), 43 (FR), 44 (4WD), 45 (MR) and 46 (RR).
//! * **Car name logos** (`car.gt2-<code>`): `arcade/arc_carlogo` (u32 count, count u32 offsets, a TIM each); ovl2's
//!   seven Arcade car lists (`800519A0` counts, `80051F14` code pointers, `80051F4C` logo numbers) give each
//!   car's logo.
//! * **Course maps** (`course.gt2-<name>`): `arcade/course_map` entry k (`arcade/course_mapinfo`; GT-ZIP packed), one
//!   188 x 200 TIM each, named by the course it maps (lowercase).

use ovol::format::Error;
use ovol::insert::Decided;
use title_disc::disc::DiscFiles;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Piece, Rect};

use crate::draw::tim::{self, Tim};
use crate::program::Build;

/// The files read.
pub const PANELS: &str = "arcade/arc_panels_us.tim";
pub const MAKER_SHEET: &str = "arcade/arc_maker.tim";
pub const CAR_LOGOS: &str = "arcade/arc_carlogo";
pub const COURSE_MAPS: &str = "arcade/course_map";
pub const COURSE_MAP_INFO: &str = "arcade/course_mapinfo";
pub const INPUTS: [&str; 6] = [
    PANELS,
    MAKER_SHEET,
    CAR_LOGOS,
    COURSE_MAPS,
    COURSE_MAP_INFO,
    crate::ui2d::OVL,
];

const BASE: u32 = 0x8001_0000;
const SPRITES: u32 = 0x8004_F518;
const LIST_COUNTS: u32 = 0x8005_19A0;
const LIST_CODES: u32 = 0x8005_1F14;
const LIST_LOGOS: u32 = 0x8005_1F4C;
const LISTS: u32 = 7;

/// The panel roles, in ovl2's record order.
pub const PANEL_ROLES: [&str; 18] = [
    "arcade.panel.single_player",
    "arcade.panel.battle",
    "arcade.panel.bonus_items",
    "arcade.panel.road_race",
    "arcade.panel.rally",
    "arcade.panel.time_trial",
    "arcade.panel.class_s",
    "arcade.panel.class_a",
    "arcade.panel.class_b",
    "arcade.panel.class_c",
    "arcade.panel.rally_car",
    "arcade.panel.easy",
    "arcade.panel.normal",
    "arcade.panel.difficult",
    "arcade.panel.professional",
    "arcade.panel.home_garage",
    "arcade.panel.guest_garage",
    "arcade.panel.load_guest_garage",
];

/// The drive badges: (role, record after the panels').
pub const BADGES: [(&str, usize); 5] = [
    ("badge.ff", 42),
    ("badge.fr", 43),
    ("badge.4wd", 44),
    ("badge.mr", 45),
    ("badge.rr", 46),
];

fn err(s: impl Into<String>) -> Error {
    Error(s.into())
}

/// ovl2 read by address.
struct Ram<'a>(&'a [u8], Build);

impl Ram<'_> {
    fn at(&self, a: u32, n: usize) -> Result<&[u8], Error> {
        let o = a
            .checked_sub(BASE)
            .ok_or_else(|| err(format!("ovl2: {a:#x} below the overlay")))? as usize;
        self.0
            .get(o..o.saturating_add(n))
            .ok_or_else(|| err(format!("ovl2: {a:#x} past the end")))
    }
    fn u16(&self, a: u32) -> Result<u16, Error> {
        let b = self.at(a, 2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&self, a: u32) -> Result<u32, Error> {
        let b = self.at(a, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn cstr(&self, a: u32) -> Result<String, Error> {
        let o = a.checked_sub(BASE).ok_or_else(|| err("ovl2: bad string"))? as usize;
        let r = self.0.get(o..).ok_or_else(|| err("ovl2: string past the end"))?;
        let e = r.iter().position(|&b| b == 0).unwrap_or(r.len()).min(64);
        Ok(String::from_utf8_lossy(&r[..e]).to_string())
    }
}

/// One sprite record.
#[derive(Clone, Copy, Debug)]
struct Sprite {
    u: u16,
    v: u16,
    clut: u16,
    w: u16,
    h: u16,
    tpage: u16,
}

fn sprite(ovl: &Ram, k: u32) -> Result<Sprite, Error> {
    let a = ovl.1.overlay(2, SPRITES) + 12 * k;
    let b = ovl.at(a, 12)?;
    Ok(Sprite {
        u: u16::from(b[0]),
        v: u16::from(b[1]),
        clut: ovl.u16(a + 2)?,
        w: ovl.u16(a + 4)?,
        h: ovl.u16(a + 6)?,
        tpage: ovl.u16(a + 8)?,
    })
}

/// A 4-bit TIM's texels as a palette image (rows of the image block's bytes, low nibble first) with `palettes`.
fn palette_texture(name: String, t: &Tim, palettes: Vec<Vec<[u8; 4]>>) -> Result<Texture, Error> {
    if t.bpp != 4 {
        return Err(err(format!("{name}: {}-bit, not 4-bit", t.bpp)));
    }
    let indices = t.halfwords.iter().flat_map(|h| h.to_le_bytes()).collect();
    Ok(Texture {
        name,
        width: t.width,
        height: t.height,
        mips: false,
        pixels: Pixels::Palette {
            bits: 4,
            indices,
            palettes,
        },
    })
}

/// The 16 colors at halfword (x, y) of a sheet loaded at VRAM x `x0`, y 0.
fn sheet_clut(t: &Tim, x0: u16, clut: u16, what: &str) -> Result<Vec<[u8; 4]>, Error> {
    let (cx, cy) = ((clut & 63) * 16, clut >> 6);
    let x = cx
        .checked_sub(x0)
        .ok_or_else(|| err(format!("{what}: CLUT x {cx} left of the sheet")))?;
    let bw = usize::from(t.block_width);
    (0..16)
        .map(|i| {
            t.halfwords
                .get(usize::from(cy) * bw + usize::from(x) + i)
                .map(|&c| tim::rgba(c))
                .ok_or_else(|| err(format!("{what}: CLUT ({cx}, {cy}) outside the sheet")))
        })
        .collect()
}

/// A sprite's rectangle in a sheet loaded at VRAM x `x0` (4-bit: 4 texels a halfword).
fn sheet_rect(s: &Sprite, x0: u16, what: &str) -> Result<Rect, Error> {
    let tx = (s.tpage & 15) * 64;
    let x = tx
        .checked_sub(x0)
        .ok_or_else(|| err(format!("{what}: page x {tx} left of the sheet")))?
        * 4
        + s.u;
    Ok(Rect {
        x,
        y: (s.tpage >> 4 & 1) * 256 + s.v,
        w: s.w,
        h: s.h,
    })
}

/// A sheet and the pieces cut from it: each (role, record), its CLUT a palette of the sheet's image.
fn sheet(
    disc: &dyn DiscFiles,
    ovl: &Ram,
    path: &str,
    x0: u16,
    cut: &[(String, u32)],
    images: &mut Vec<Texture>,
    pieces: &mut Vec<Piece>,
) -> Result<(), Error> {
    let d = disc
        .file(path)
        .ok_or_else(|| err(format!("{path}: not in this image")))?;
    let t = tim::parse(&d, 0).map_err(|e| err(format!("{path}: {}", e.0)))?;
    let mut palettes: Vec<Vec<[u8; 4]>> = Vec::new();
    let image = images.len() as u32;
    for (role, k) in cut {
        let s = sprite(ovl, *k)?;
        let what = format!("{path} record {k}");
        let rect = sheet_rect(&s, x0, &what)?;
        if u32::from(rect.x) + u32::from(rect.w) > t.width || u32::from(rect.y) + u32::from(rect.h) > t.height {
            return Err(err(format!("{what}: outside the sheet")));
        }
        let pal = sheet_clut(&t, x0, s.clut, &what)?;
        let palette = match palettes.iter().position(|p| *p == pal) {
            Some(i) => i,
            None => {
                palettes.push(pal);
                palettes.len() - 1
            }
        } as u16;
        pieces.push(Piece {
            name: role.clone(),
            image,
            palette,
            rect,
        });
    }
    images.push(palette_texture(path.to_string(), &t, palettes)?);
    Ok(())
}

/// The maker byte's logo record: None for a maker with no Arcade logo.
pub fn logo_of_maker(maker: usize) -> Option<usize> {
    match maker {
        1..=11 => Some(maker - 1),
        13..=14 => Some(maker - 2),
        21 => Some(25),
        16..=27 => Some(maker - 3),
        28..=38 => Some(maker - 2),
        _ => None,
    }
}

/// A TIM with its own CLUT as one palette image, the whole image one piece.
fn whole(name: String, role: String, t: &Tim, images: &mut Vec<Texture>, pieces: &mut Vec<Piece>) -> Result<(), Error> {
    let clut = t.clut.as_ref().ok_or_else(|| err(format!("{name}: no CLUT")))?;
    let pal: Vec<[u8; 4]> = (0..16).map(|i| tim::rgba(clut.get(i).copied().unwrap_or(0))).collect();
    let (w, h) = (
        u16::try_from(t.width).map_err(|_| err(format!("{name}: too wide")))?,
        u16::try_from(t.height).map_err(|_| err(format!("{name}: too tall")))?,
    );
    images.push(palette_texture(name, t, vec![pal])?);
    pieces.push(Piece {
        name: role,
        image: (images.len() - 1) as u32,
        palette: 0,
        rect: Rect { x: 0, y: 0, w, h },
    });
    Ok(())
}

/// Adds GT2's Arcade art (module docs) to `images` and `pieces`; `decided` names the makers.
pub fn add(
    disc: &dyn DiscFiles,
    images: &mut Vec<Texture>,
    pieces: &mut Vec<Piece>,
    decided: &Decided,
) -> Result<(), Error> {
    let ovl_file = disc
        .file(crate::ui2d::OVL)
        .ok_or_else(|| err(format!("{}: not in this image", crate::ui2d::OVL)))?;
    let ovl2 = crate::ui2d::overlay(&ovl_file, 2)?;
    let ovl = Ram(&ovl2, crate::program::read(disc)?.2);

    // the row panels
    let cut: Vec<(String, u32)> = PANEL_ROLES
        .iter()
        .enumerate()
        .map(|(k, r)| (r.to_string(), k as u32))
        .collect();
    sheet(disc, &ovl, PANELS, 384, &cut, images, pieces)?;

    // maker logos and drive badges
    let mut cut: Vec<(String, u32)> = Vec::new();
    for (byte, id) in &crate::names::MakerNames::of(decided).by_byte {
        if let Some(logo) = logo_of_maker(usize::from(*byte)) {
            cut.push((format!("maker.{id}"), 18 + logo as u32));
        }
    }
    for (role, k) in BADGES {
        cut.push((role.to_string(), 18 + k as u32));
    }
    sheet(disc, &ovl, MAKER_SHEET, 704, &cut, images, pieces)?;

    // car name logos, each the logo ovl2's lists name for the car (a car in two lists has one logo)
    let logos = disc
        .file(CAR_LOGOS)
        .ok_or_else(|| err(format!("{CAR_LOGOS}: not in this image")))?;
    let le32 = |o: usize| -> Result<u32, Error> {
        logos
            .get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| err(format!("{CAR_LOGOS}: short at {o:#x}")))
    };
    let n_logos = le32(0)? as usize;
    let mut seen: Vec<String> = Vec::new();
    for list in 0..LISTS {
        let n = ovl.u16(ovl.1.overlay(2, LIST_COUNTS) + 2 * list)? as u32;
        let codes = ovl.u32(ovl.1.overlay(2, LIST_CODES) + 4 * list)?;
        let recs = ovl.u32(ovl.1.overlay(2, LIST_LOGOS) + 4 * list)?;
        for i in 0..n {
            let code = ovl.cstr(ovl.u32(codes + 4 * i)?)?;
            let rec = ovl.u16(recs + 2 * i)? as usize;
            if seen.contains(&code) {
                continue;
            }
            if rec >= n_logos {
                return Err(err(format!("{CAR_LOGOS}: {code}: no logo {rec} ({n_logos})")));
            }
            let t = tim::parse(&logos, le32(4 + 4 * rec)? as usize)
                .map_err(|e| err(format!("{CAR_LOGOS}#{rec}: {}", e.0)))?;
            whole(
                format!("{CAR_LOGOS}#{rec}"),
                format!("car.gt2-{code}"),
                &t,
                images,
                pieces,
            )?;
            seen.push(code);
        }
    }

    // course maps, by the course each maps
    let info = disc
        .file(COURSE_MAP_INFO)
        .ok_or_else(|| err(format!("{COURSE_MAP_INFO}: not in this image")))?;
    let n = info
        .get(..4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| err(format!("{COURSE_MAP_INFO}: empty")))? as usize;
    let pics = crate::pictures::Pictures::new(disc);
    let mut names: Vec<String> = Vec::new();
    for k in 0..n.min(4096) {
        let (t, name) = pics.course_map(k)?;
        let name = name.to_ascii_lowercase();
        if names.contains(&name) {
            continue;
        }
        whole(
            format!("{COURSE_MAPS}#{k}"),
            format!("course.gt2-{name}"),
            &t,
            images,
            pieces,
        )?;
        names.push(name);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
