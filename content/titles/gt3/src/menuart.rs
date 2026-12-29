//! GT3's menu art as a [`Ui2d`] record: `gt3-menu` in `menu.ovf`, read from the menu pages in `GT3.VOL` in
//! place. Nothing is redrawn; every texel and palette is the disc's.
//!
//! A menu page file `menu/<language>/<page>.pmb` holds its images in a table: u32 count at +8, u32 table offset at
//! +12, 8 bytes an image (+4: the image's offset in the file); an image is a `Tex1` texture set, raw or as a gzip
//! member. In a menu `Tex1` the uploads are in the texture's own format (PSMT8 or PSMT4 indices, then the CLUT as
//! PSMCT32): upload records of 12 bytes (u16 block, u8 width in 64s, u8 format, u16 w, u16 h) after the u32 start of
//! the data; entries of 0x28 bytes (TEX0 at +0, CLAMP at +0x20). The picture is the CLAMP region (region clamp from
//! 0: `maxu + 1` x `maxv + 1`), read back through the GS memory ([`Gs`]).
//!
//! Each picture is one palette image (8- or 4-bit, its CLUT as the one palette; GS alpha doubled, 0x80 is 255; a
//! texture with TCC 0 opaque). The US English pages of the PAL disc (`menu/US/`) are read.

use ovol::format::Error;
use ovol::models::records::origin::Input;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Piece, Rect, Ui2d, menu_id};

use crate::draw::files::Tex0;
use crate::draw::gs::Gs;
use crate::vol::{Gt3Disc, inflate};

/// The page files read, in reading order.
pub const INPUTS: [&str; 11] = [
    "menu/US/gt_mode2.pmb",
    "menu/US/gt_mode101.pmb",
    "menu/US/gt_mode3.pmb",
    "menu/US/arcade1.pmb",
    "menu/US/gt_mode505.pmb",
    "menu/US/gt_mode401.pmb",
    "menu/US/gt_mode702.pmb",
    "menu/US/gt_mode312.pmb",
    "menu/US/gt_mode316.pmb",
    "menu/US/gt_mode201.pmb",
    "menu/US/setting1.pmb",
];

/// The record's content ID.
pub fn id() -> String {
    menu_id("gt3")
}

/// The pieces: role, page file (an index into [`INPUTS`]), image number. Each piece is its whole picture.
const PIECES: [(&str, usize, usize); 139] = [
    // the license badges (32 x 32)
    ("license.a", 0, 269),
    ("license.b", 0, 270),
    ("license.ia", 0, 271),
    ("license.ib", 0, 272),
    ("license.s", 0, 273),
    ("license.r", 0, 274),
    // the Simulation Mode map's place signs (120 x 91) and the map itself (640 x 448)
    ("tile.home", 1, 0),
    ("tile.garage", 1, 0),
    ("tile.tune_shop", 1, 1),
    ("tile.gt_auto", 1, 3),
    ("tile.machine_test", 1, 4),
    ("tile.events", 1, 5),
    ("tile.map", 1, 7),
    // Replay Theater's sign (344 x 144)
    ("tile.replays", 2, 10),
    // the rally events' picture (643 x 450)
    ("tile.rally", 4, 29),
    // the License Center's background (640 x 448)
    ("tile.license_center", 5, 6),
    // the Machine Test bars (540 x 80)
    ("tile.mt_400", 6, 1),
    ("tile.mt_1000", 6, 2),
    ("tile.mt_max", 6, 0),
    // the dealerships' and the used car lot's backgrounds (640 x 448)
    ("tile.dealerships", 7, 13),
    ("tile.used_cars", 8, 2),
    // GT Auto's art: GT3's Tune Shop page (gt_mode201) and its pre-race parts and settings page (setting1)
    // the Tune Shop's photos (640 x 448)
    ("shop.photo-chassis", 9, 51),
    ("shop.photo-engine", 9, 52),
    ("shop.photo-drivetrain", 9, 53),
    ("shop.photo-turbo", 9, 54),
    ("shop.photo-tires", 9, 55),
    ("shop.photo-cabin", 9, 56),
    // its drawings of parts (512 x 223 to 226); a kind with one drawing has it for every stage
    ("shop.part-suspension-1", 9, 66),
    ("shop.part-suspension-2", 9, 67),
    ("shop.part-suspension-3", 9, 68),
    ("shop.part-brakes-1", 9, 69),
    ("shop.part-brake_controller-1", 9, 70),
    ("shop.part-clutch-1", 9, 95),
    ("shop.part-clutch-2", 9, 96),
    ("shop.part-clutch-3", 9, 97),
    ("shop.part-flywheel-1", 9, 98),
    ("shop.part-flywheel-2", 9, 99),
    ("shop.part-flywheel-3", 9, 100),
    ("shop.part-driveshaft-1", 9, 101),
    ("shop.part-transmission-1", 9, 102),
    ("shop.part-transmission-2", 9, 103),
    ("shop.part-transmission-3", 9, 104),
    ("shop.part-lsd-1", 9, 105),
    ("shop.part-muffler-1", 9, 132),
    ("shop.part-muffler-2", 9, 133),
    ("shop.part-muffler-3", 9, 134),
    ("shop.part-na_tune-1", 9, 135),
    ("shop.part-port_polish-1", 9, 136),
    ("shop.part-engine_balance-1", 9, 137),
    ("shop.part-displacement-1", 9, 138),
    ("shop.part-computer-1", 9, 139),
    ("shop.part-weight_reduction-1", 9, 161),
    ("shop.part-control_box-1", 9, 162),
    ("shop.part-turbo-1", 9, 177),
    ("shop.part-intercooler-1", 9, 178),
    ("shop.part-intercooler-2", 9, 179),
    ("shop.part-tires-1", 9, 193),
    // its stage icons (52 x 52), by GT2's stages: the LSD's 1-way, 2-way, 1.5-way, full custom, yaw control
    ("shop.stage-suspension-1", 9, 57),
    ("shop.stage-suspension-2", 9, 58),
    ("shop.stage-suspension-3", 9, 59),
    ("shop.stage-brakes-1", 9, 60),
    ("shop.stage-brake_controller-1", 9, 61),
    ("shop.stage-clutch-1", 9, 79),
    ("shop.stage-clutch-2", 9, 80),
    ("shop.stage-clutch-3", 9, 81),
    ("shop.stage-flywheel-1", 9, 82),
    ("shop.stage-flywheel-2", 9, 83),
    ("shop.stage-flywheel-3", 9, 84),
    ("shop.stage-driveshaft-1", 9, 85),
    ("shop.stage-transmission-1", 9, 86),
    ("shop.stage-transmission-2", 9, 87),
    ("shop.stage-transmission-3", 9, 88),
    ("shop.stage-lsd-1", 9, 89),
    ("shop.stage-lsd-3", 9, 90),
    ("shop.stage-lsd-2", 9, 91),
    ("shop.stage-lsd-4", 9, 92),
    ("shop.stage-muffler-1", 9, 120),
    ("shop.stage-muffler-2", 9, 121),
    ("shop.stage-muffler-3", 9, 122),
    ("shop.stage-na_tune-1", 9, 123),
    ("shop.stage-na_tune-2", 9, 124),
    ("shop.stage-na_tune-3", 9, 125),
    ("shop.stage-port_polish-1", 9, 126),
    ("shop.stage-engine_balance-1", 9, 127),
    ("shop.stage-displacement-1", 9, 128),
    ("shop.stage-computer-1", 9, 129),
    ("shop.stage-weight_reduction-1", 9, 154),
    ("shop.stage-weight_reduction-2", 9, 155),
    ("shop.stage-weight_reduction-3", 9, 156),
    ("shop.stage-lsd-5", 9, 157),
    ("shop.stage-turbo-1", 9, 169),
    ("shop.stage-turbo-2", 9, 170),
    ("shop.stage-turbo-3", 9, 171),
    ("shop.stage-turbo-4", 9, 172),
    ("shop.stage-intercooler-1", 9, 173),
    ("shop.stage-intercooler-2", 9, 174),
    // Change Parts' and Change Settings' icons (52 x 52, the wheel 48 x 48)
    ("shop.slot-wheels", 10, 5),
    ("shop.slot-suspension", 10, 8),
    ("shop.slot-brakes", 10, 9),
    ("shop.slot-brake_controller", 10, 10),
    ("shop.slot-muffler", 10, 11),
    ("shop.slot-computer", 10, 12),
    ("shop.slot-na_tune", 10, 13),
    ("shop.slot-port_polish", 10, 14),
    ("shop.slot-engine_balance", 10, 15),
    ("shop.slot-displacement", 10, 16),
    ("shop.slot-turbo", 10, 17),
    ("shop.slot-intercooler", 10, 18),
    ("shop.slot-transmission", 10, 19),
    ("shop.slot-clutch", 10, 20),
    ("shop.slot-flywheel", 10, 21),
    ("shop.slot-lsd", 10, 22),
    ("shop.slot-driveshaft", 10, 23),
    ("shop.slot-tires", 10, 24),
    ("shop.slot-weight_reduction", 10, 27),
    ("shop.slot-asc", 10, 28),
    ("shop.slot-tcs", 10, 29),
    ("shop.slot-racing_modification", 10, 45),
    // the settings' icons, the car drawings (front, side, top) and the metal behind them
    ("shop.set-spring", 10, 33),
    ("shop.set-ride_height", 10, 34),
    ("shop.set-damper", 10, 35),
    ("shop.set-bound", 10, 36),
    ("shop.set-rebound", 10, 37),
    ("shop.set-camber", 10, 38),
    ("shop.set-toe", 10, 39),
    ("shop.set-stabilizer", 10, 40),
    ("shop.set-lsd_initial", 10, 41),
    ("shop.set-lsd_accel", 10, 42),
    ("shop.set-lsd_decel", 10, 43),
    ("shop.set-gears", 10, 44),
    ("shop.set-downforce", 10, 45),
    ("shop.set-brake_balance", 10, 10),
    ("shop.set-yaw_control", 10, 25),
    ("shop.set-asc", 10, 28),
    ("shop.set-tcs", 10, 29),
    ("shop.car-front", 10, 64),
    ("shop.car-side", 10, 56),
    ("shop.car-top", 10, 69),
    ("shop.back-settings", 10, 7),
];

/// The title logo: page file, image number (the A-spec logo, 400 x 250).
const LOGO: (usize, usize) = (3, 89);

/// Texel (`x`, `y`) of `t` as RGBA through palette 0.
fn texel_rgba(t: &Texture, x: u32, y: u32) -> Option<[u8; 4]> {
    let i = (y * t.width + x) as usize;
    match &t.pixels {
        Pixels::Palette {
            bits: 8,
            indices,
            palettes,
        } => palettes.first()?.get(usize::from(*indices.get(i)?)).copied(),
        Pixels::Palette {
            bits: 4,
            indices,
            palettes,
        } => {
            let b = *indices.get(y as usize * (t.width as usize).div_ceil(2) + x as usize / 2)?;
            palettes.first()?.get(usize::from((b >> ((x & 1) * 4)) & 15)).copied()
        }
        Pixels::Rgba8(v) => v.get(4 * i..4 * i + 4).map(|c| [c[0], c[1], c[2], c[3]]),
        _ => None,
    }
}

/// The GT mark of the title logo: the texels joined (4 ways, through texels not clear) to a strongly blue or red
/// texel; the lettering under it does not touch the mark, so it is left out. Every other texel is made clear (a
/// palette entry with alpha 0, the texture's own). Gives the masked copy and the mark's bounding rectangle.
fn mark(t: &Texture) -> Result<(Texture, Rect), Error> {
    let (w, h) = (t.width, t.height);
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            px.push(texel_rgba(t, x, y).ok_or_else(|| err(format!("{}: texel {x},{y} unreadable", t.name)))?);
        }
    }
    let colored = |c: &[u8; 4]| c[3] > 0 && (i32::from(c[2]) - i32::from(c[0])).abs() > 60;
    let mut keep = vec![false; px.len()];
    let mut todo: Vec<usize> = (0..px.len()).filter(|&i| colored(&px[i])).collect();
    for &i in &todo {
        keep[i] = true;
    }
    while let Some(i) = todo.pop() {
        let (x, y) = ((i as u32) % w, (i as u32) / w);
        let near = [
            (x > 0).then(|| i - 1),
            (x + 1 < w).then(|| i + 1),
            (y > 0).then(|| i - w as usize),
            (y + 1 < h).then(|| i + w as usize),
        ];
        for j in near.into_iter().flatten() {
            if !keep[j] && px[j][3] > 0 {
                keep[j] = true;
                todo.push(j);
            }
        }
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, _) in keep.iter().enumerate().filter(|(_, k)| **k) {
        let (x, y) = ((i as u32) % w, (i as u32) / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if x0 > x1 {
        return Err(err(format!("{}: no blue or red texel", t.name)));
    }
    let pixels = match &t.pixels {
        Pixels::Palette {
            bits,
            indices,
            palettes,
        } => {
            let clear = palettes
                .first()
                .and_then(|p| p.iter().position(|c| c[3] == 0))
                .ok_or_else(|| err(format!("{}: no clear palette entry", t.name)))? as u8;
            let mut ix = indices.clone();
            for (i, _) in keep.iter().enumerate().filter(|(_, k)| !**k) {
                let (x, y) = ((i as u32) % w, (i as u32) / w);
                if *bits == 8 {
                    ix[i] = clear;
                } else {
                    let o = y as usize * (w as usize).div_ceil(2) + x as usize / 2;
                    let sh = (x & 1) * 4;
                    ix[o] = (ix[o] & !(15 << sh)) | (clear << sh);
                }
            }
            Pixels::Palette {
                bits: *bits,
                indices: ix,
                palettes: palettes.clone(),
            }
        }
        _ => {
            let mut v = Vec::with_capacity(px.len() * 4);
            for (c, k) in px.iter().zip(&keep) {
                v.extend_from_slice(if *k { c } else { &[0; 4] });
            }
            Pixels::Rgba8(v)
        }
    };
    let rect = Rect {
        x: x0 as u16,
        y: y0 as u16,
        w: (x1 - x0 + 1) as u16,
        h: (y1 - y0 + 1) as u16,
    };
    Ok((
        Texture {
            name: format!("{} gt mark", t.name),
            width: w,
            height: h,
            mips: false,
            pixels,
        },
        rect,
    ))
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

fn le64(b: &[u8], o: usize) -> Result<u64, Error> {
    Ok(u64::from(le32(b, o)?) | u64::from(le32(b, o + 4)?) << 32)
}

/// Image `k` of a `.pmb` page file: its `Tex1` set, inflated when stored as gzip.
fn pmb_image(b: &[u8], k: usize, what: &str) -> Result<Vec<u8>, Error> {
    let (n, table) = (le32(b, 8)? as usize, le32(b, 12)? as usize);
    if k >= n {
        return Err(err(format!("{what}: no image {k} of {n}")));
    }
    let off = le32(b, table + 8 * k + 4)? as usize;
    let raw = b
        .get(off..)
        .ok_or_else(|| err(format!("{what} image {k}: past the end")))?;
    let x = if raw.get(..2) == Some(&[0x1F, 0x8B]) {
        inflate(raw).map_err(|e| err(format!("{what} image {k}: {}", e.0)))?.0
    } else {
        raw.to_vec()
    };
    if x.get(..4) != Some(b"Tex1".as_slice()) {
        return Err(err(format!("{what} image {k}: not a Tex1")));
    }
    let size = le32(&x, 12)? as usize;
    Ok(x.get(..size).unwrap_or(&x).to_vec())
}

/// The first texture of a menu `Tex1` set as a palette image (RGBA8 for a direct-color texture).
pub fn picture(d: &[u8], name: &str) -> Result<Texture, Error> {
    let bad = |s: &str| err(format!("{name}: {s}"));
    let (n, nu) = (usize::from(le16(d, 0x14)?), usize::from(le16(d, 0x16)?));
    let (eo, uo) = (le32(d, 0x18)? as usize, le32(d, 0x1C)? as usize);
    if n == 0 {
        return Err(bad("no texture"));
    }
    let mut gs = Gs::default();
    let mut p = le32(d, uo)? as usize;
    for j in 0..nu {
        let r = uo + 4 + 12 * j;
        let (dbp, dbw, psm) = (le16(d, r)?, le16(d, r + 2)? & 0xFF, le16(d, r + 2)? >> 8);
        let (w, h) = (usize::from(le16(d, r + 4)?), usize::from(le16(d, r + 6)?));
        let nb = match psm {
            0 => 4 * w * h,
            1 => 3 * w * h,
            2 | 10 => 2 * w * h,
            19 => w * h,
            20 => (w * h).div_ceil(2),
            f => return Err(bad(&format!("upload {j} in format {f}"))),
        };
        let data = d
            .get(p..p + nb)
            .ok_or_else(|| bad(&format!("upload {j} past the end")))?;
        gs.write(u32::from(psm), u32::from(dbp), u32::from(dbw), w as u32, h as u32, data)
            .map_err(|e| bad(&e))?;
        p += nb;
    }
    let t = Tex0::of(le64(d, eo)?);
    let clamp = le64(d, eo + 0x20)?;
    let f = |s: u32, w: u32| ((clamp >> s) & ((1u64 << w) - 1)) as u32;
    let (wms, wmt, minu, maxu, minv, maxv) = (f(0, 2), f(2, 2), f(4, 10), f(14, 10), f(24, 10), f(34, 10));
    let mut w = t.tw;
    let mut h = t.th;
    if wms == 2 && minu == 0 && maxu < w {
        w = maxu + 1;
    }
    if wmt == 2 && minv == 0 && maxv < h {
        h = maxv + 1;
    }
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return Err(bad(&format!("a {w} x {h} texture")));
    }
    let color = |c: [u8; 4]| {
        let a = if t.tcc == 0 {
            255
        } else {
            (u32::from(c[3]) * 2).min(255) as u8
        };
        [c[0], c[1], c[2], a]
    };
    let pixels = match t.psm {
        20 => {
            let stride = (w as usize).div_ceil(2);
            let mut indices = vec![0u8; stride * h as usize];
            for y in 0..h {
                for x in 0..w {
                    let v = gs.r4(t.tbp, t.tbw, x, y);
                    indices[y as usize * stride + x as usize / 2] |= v << ((x & 1) * 4);
                }
            }
            let pal = (0..16).map(|i| color(gs.clut(t.cbp, t.cpsm, t.csa * 16 + i))).collect();
            Pixels::Palette {
                bits: 4,
                indices,
                palettes: vec![pal],
            }
        }
        19 => {
            let mut indices = Vec::with_capacity((w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    indices.push(gs.r8(t.tbp, t.tbw, x, y));
                }
            }
            let pal = (0..256).map(|i| color(gs.clut(t.cbp, t.cpsm, i))).collect();
            Pixels::Palette {
                bits: 8,
                indices,
                palettes: vec![pal],
            }
        }
        0..=2 => {
            let mut v = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let c = match t.psm {
                        2 => gs.r16(t.tbp, t.tbw, x, y),
                        _ => gs.r32(t.tbp, t.tbw, x, y),
                    };
                    v.extend_from_slice(&color(if t.psm == 1 { [c[0], c[1], c[2], 0x80] } else { c }));
                }
            }
            Pixels::Rgba8(v)
        }
        f => return Err(bad(&format!("texture format {f}"))),
    };
    Ok(Texture {
        name: name.to_string(),
        width: w,
        height: h,
        mips: false,
        pixels,
    })
}

/// GT3's menu art from the disc: the license badges, the Simulation Mode map and its place signs, Replay Theater's
/// sign, the Tune Shop's photos, drawings and icons, the title logo and the GT mark alone (`logo.gt`, masked out of the title logo).
pub fn build(gt3: &Gt3Disc) -> Result<Ui2d, Error> {
    let files = INPUTS.iter().map(|p| gt3.contents(p)).collect::<Result<Vec<_>, _>>()?;
    let mut images: Vec<Texture> = Vec::new();
    let mut made: Vec<((usize, usize), u32)> = Vec::new();
    let mut image_of = |f: usize, k: usize, images: &mut Vec<Texture>| -> Result<u32, Error> {
        if let Some(&(_, i)) = made.iter().find(|(key, _)| *key == (f, k)) {
            return Ok(i);
        }
        let what = format!("{} image {k}", INPUTS[f]);
        images.push(picture(&pmb_image(&files[f], k, INPUTS[f])?, &what)?);
        let i = (images.len() - 1) as u32;
        made.push(((f, k), i));
        Ok(i)
    };
    let mut pieces = Vec::new();
    for (role, (f, k)) in PIECES
        .iter()
        .map(|&(r, f, k)| (r, (f, k)))
        .chain(std::iter::once(("title.logo", LOGO)))
    {
        let image = image_of(f, k, &mut images)?;
        let t = &images[image as usize];
        pieces.push(Piece {
            name: role.into(),
            image,
            palette: 0,
            rect: Rect {
                x: 0,
                y: 0,
                w: t.width as u16,
                h: t.height as u16,
            },
        });
    }
    let logo = image_of(LOGO.0, LOGO.1, &mut images)?;
    let (masked, rect) = mark(&images[logo as usize])?;
    images.push(masked);
    pieces.push(Piece {
        name: "logo.gt".into(),
        image: (images.len() - 1) as u32,
        palette: 0,
        rect,
    });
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
