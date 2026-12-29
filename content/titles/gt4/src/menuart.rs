//! GT4's menu art as a [`Ui2d`] record: `gt4-menu` in `menu.ovf`, read from the GT Mode menu packs in
//! `GT4.VOL` in place. Nothing is redrawn; every texel and palette is the disc's.
//!
//! A pack `GT4.VOL/projects/gtmode/US/<Root>.gpb` (magic `gpb1` or `gpb2`) holds named entries: u32 count at +12, then
//! entries of 8 (`gpb1`) or 16 (`gpb2`) bytes from +0x10: u32 name offset (a NUL-ended path such as
//! `image/gtmode/home/La.png`), u32 data offset, and in `gpb2` a u32 data size. Entry data may be packed (`C5 EE F7
//! FF`, [`crate::vol::unpack`]); a picture is a `Tex1` texture set, a `.swf` entry an `STRB` screen whose `Tex1`
//! sets sit on 16-byte boundaries (`name#k` below is its set k). A menu `Tex1` uploads its texels in the texture's
//! own format; the picture is its CLAMP region, read back through the GS memory ([`Gs`]).
//!
//! Each picture is one palette image (8- or 4-bit, its CLUT the one palette) or RGBA8 for a direct-color texture;
//! GS alpha doubled (0x80 is 255); a texture with TCC 0 opaque. The US packs are read.

use ovol::format::Error;
use ovol::models::records::origin::Input;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Piece, Rect, Ui2d, menu_id};

use crate::draw::gs::{Gs, Tex0};
use crate::vol::{Gt4Disc, unpack};

/// The packs read, in reading order.
pub const INPUTS: [&str; 11] = [
    "GT4.VOL/projects/gtmode/US/StatusRoot.gpb",
    "GT4.VOL/projects/gtmode/US/LicenseDetailRoot.gpb",
    "GT4.VOL/projects/gtmode/US/BeginnerHall.gpb",
    "GT4.VOL/projects/gtmode/US/CourseEntryRoot.gpb",
    "GT4.VOL/projects/gtmode/US/GTAutoRoot.gpb",
    "GT4.VOL/projects/gtmode/US/DealerRoot.gpb",
    "GT4.VOL/projects/gtmode/US/UsedCarRoot.gpb",
    "GT4.VOL/projects/gtmode/US/HomeRoot.gpb",
    "GT4.VOL/projects/arcade/US/TopRoot.gpb",
    "GT4.VOL/projects/gtmode/US/MissionRoot.gpb",
    "GT4.VOL/projects/gtmode/US/EnduranceHall.gpb",
];

/// The record's content ID.
pub fn id() -> String {
    menu_id("gt4")
}

/// The pieces: role, pack (an index into [`INPUTS`]), entry. Each piece is its whole picture.
const PIECES: [(&str, usize, &str); 16] = [
    // the license badges of the Status page (54 x 43; S 54 x 80)
    ("license.b", 0, "image/gtmode/home/Lb.png"),
    ("license.a", 0, "image/gtmode/home/La.png"),
    ("license.ib", 0, "image/gtmode/home/Lib.png"),
    ("license.ia", 0, "image/gtmode/home/Lia.png"),
    ("license.s", 0, "image/gtmode/home/Ls.png"),
    // the license page's photo (640 x 480)
    ("tile.license_center", 1, "image/gtmode/license/l0a.png"),
    // the event halls' screen (640 x 480)
    ("tile.events", 2, "image/gtmode/event/hall.swf#0"),
    // the mission hall's backdrop and the endurance hall's first picture (640 x 480 each)
    ("tile.mission", 9, "image/gtmode/mission/mission_bg.png"),
    ("tile.endurance", 10, "image/gtmode/event/endurance.swf#1"),
    // the Machine Test course signs (120 x 78)
    ("tile.machine_test", 3, "image/gtmode/course/icon_mtmax_testcourse.png"),
    ("tile.mt_400", 3, "image/gtmode/course/icon_mt400_testcourse.png"),
    ("tile.mt_1000", 3, "image/gtmode/course/icon_mt1000_testcourse.png"),
    ("tile.mt_max", 3, "image/gtmode/course/icon_mtmax_testcourse.png"),
    // GT Auto's title (230 x 68), the dealers' Japan wall (640 x 260), the used car lot (640 x 480), Home's garage
    // sign (94 x 88)
    ("tile.gt_auto", 4, "image/gtmode/gtauto/title_gt_auto.png"),
    ("tile.dealerships", 5, "image/gtmode/dealer/wall_japan.png"),
    ("tile.used_cars", 6, "image/gtmode/usedcar/used_bg.png"),
];

/// Home's garage sign: pack, entry.
const GARAGE: (usize, &str) = (7, "image/gtmode/home/garage.png");

/// The Gran Turismo mark (`logo.gt`): pack, entry, rectangle. The arcade top page's logo (400 x 240: the blue G
/// and red T over "GRAN TURISMO 4", all in a white glow). The mark and its glow are alone above row 150 and left
/// of column 330; from row 150 the glow joins the lettering's, so the rectangle stops there and cuts the last 9
/// rows of the G's tail tip.
const MARK: (usize, &str, Rect) = (
    8,
    "image/arcade/top/JP/gt.png",
    Rect {
        x: 69,
        y: 0,
        w: 261,
        h: 150,
    },
);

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

/// Entry `name` of a pack (`name#k`: set k of an `STRB` entry), its `Tex1` set.
fn gpb_picture(b: &[u8], name: &str, what: &str) -> Result<Vec<u8>, Error> {
    let es = match b.get(..4) {
        Some(b"gpb1") => 8,
        Some(b"gpb2") => 16,
        _ => return Err(err(format!("{what}: not a gpb pack"))),
    };
    let (entry, set) = match name.split_once('#') {
        Some((e, k)) => (
            e,
            Some(k.parse::<usize>().map_err(|_| err(format!("{name}: bad set number")))?),
        ),
        None => (name, None),
    };
    let n = le32(b, 12)? as usize;
    for k in 0..n {
        let no = le32(b, 0x10 + es * k)? as usize;
        let tail = b.get(no..).ok_or_else(|| err(format!("{what}: a name past the end")))?;
        let nm = &tail[..tail.iter().position(|&c| c == 0).unwrap_or(tail.len())];
        if nm != entry.as_bytes() {
            continue;
        }
        let d = le32(b, 0x14 + es * k)? as usize;
        let end = if es == 16 {
            d + le32(b, 0x18 + es * k)? as usize
        } else if k + 1 < n {
            le32(b, 0x14 + es * (k + 1))? as usize
        } else {
            b.len()
        };
        let raw = b
            .get(d..end.min(b.len()))
            .ok_or_else(|| err(format!("{what} {name}: past the end")))?;
        let x = unpack(raw)?;
        let at = match set {
            None => 0,
            Some(s) => tex1_sets(&x)
                .get(s)
                .copied()
                .ok_or_else(|| err(format!("{what} {name}: no Tex1 set {s}")))?,
        };
        if x.get(at..at + 4) != Some(b"Tex1".as_slice()) {
            return Err(err(format!("{what} {name}: not a Tex1")));
        }
        let size = le32(&x, at + 12)? as usize;
        return x
            .get(at..at + size)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| err(format!("{what} {name}: Tex1 past the end")));
    }
    Err(err(format!("{what}: no entry {entry}")))
}

/// The offsets of the `Tex1` sets in `b` (16-byte boundaries, each set stepped over by its size).
fn tex1_sets(b: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut o = 0;
    while o + 0x30 <= b.len() {
        let size = le32(b, o + 12).unwrap_or(0) as usize;
        if &b[o..o + 4] == b"Tex1" && (0x30..=b.len() - o).contains(&size) {
            out.push(o);
            o += size.next_multiple_of(16);
        } else {
            o += 16;
        }
    }
    out
}

/// The first texture of a menu `Tex1` set as a palette image (RGBA8 for a direct-color texture).
pub fn picture(d: &[u8], name: &str) -> Result<Texture, Error> {
    let bad = |s: &str| err(format!("{name}: {s}"));
    let (n, nu) = (usize::from(le16(d, 0x14)?), usize::from(le16(d, 0x16)?));
    let (eo, uo) = (le32(d, 0x18)? as usize, le32(d, 0x1C)? as usize);
    if n == 0 || eo == 0 {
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

/// GT4's menu art from the disc: the license badges, the tile pictures of [`PIECES`] and the GT mark ([`MARK`]).
pub fn build(gt4: &Gt4Disc) -> Result<Ui2d, Error> {
    let mut packs: Vec<Option<Vec<u8>>> = vec![None; INPUTS.len()];
    let mut images: Vec<Texture> = Vec::new();
    let mut made: Vec<((usize, &str), u32)> = Vec::new();
    let mut pieces = Vec::new();
    for (role, f, e) in PIECES
        .iter()
        .copied()
        .chain(std::iter::once(("tile.garage", GARAGE.0, GARAGE.1)))
        .chain(std::iter::once(("logo.gt", MARK.0, MARK.1)))
    {
        let image = match made.iter().find(|(k, _)| *k == (f, e)) {
            Some(&(_, i)) => i,
            None => {
                if packs[f].is_none() {
                    packs[f] = Some(gt4.contents(INPUTS[f])?);
                }
                let pack = packs[f].as_deref().unwrap_or_default();
                let what = format!("{} {e}", INPUTS[f]);
                images.push(picture(&gpb_picture(pack, e, INPUTS[f])?, &what)?);
                let i = (images.len() - 1) as u32;
                made.push(((f, e), i));
                i
            }
        };
        let t = &images[image as usize];
        pieces.push(Piece {
            name: role.into(),
            image,
            palette: 0,
            rect: if role == "logo.gt" {
                MARK.2
            } else {
                Rect {
                    x: 0,
                    y: 0,
                    w: t.width as u16,
                    h: t.height as u16,
                }
            },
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
