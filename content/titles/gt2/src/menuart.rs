//! GT2's menu art as a [`Ui2d`] record: `gt2-menu` in `menu.ovf`, composed from the GT Mode menu archive on
//! the disc. Nothing is redrawn: each image is a GT Mode page as ovl4 draws it, picture tiles then label tiles, every
//! texel the disc's.
//!
//! * `gtmenu/commonpic.dat` member k (index `commonpic.idx`: u32 count, count + 1 u32 offsets; member k at
//!   `offset[k] & ~3` up to `offset[k + 1] & ~3`): `GTMP`, a 32 x 63 tilemap of 16 x 8 cells at +4, 16 CLUTs of 256
//!   colors at +0x1F84 (VRAM (0, 504)), 8-bit pixels from +0x4000 (VRAM (768, 0), 256 halfwords a row).
//! * `gtmenu/usa/gtmenudat.dat` member k is page k, a gzip member (index `gtmenudat.idx`, the same form, size
//!   `offset[k + 1] - offset[k]`): groups, items, flags, parent, the picture's member number, then the `GMLL` label
//!   layer (cell words, 32 CLUTs of 16 colors at VRAM (576, 248), a 4-bit atlas at (640, 256)).
//! * A cell word with bit 7 set is a flat 16 x 8 tile (color bits 16-30; page flag 9 skips black label tiles); else
//!   a 16 x 8 sprite: column bits 0-6, row bits 8-15 (x 8), u bits 16-19 (x 16), v bits 21-25 (x 8); a picture
//!   sprite is 8-bit (tpage x 768 + 128 bit 20, y 256 bit 26; CLUT bits 28-31: (256 (t & 1), 504 + (t >> 1))), a
//!   label sprite 4-bit (tpage x 640 + 64 bit 20, y 256; CLUT bits 27-31: (576 + 16 (t & 3), 248 + (t >> 2))).
//!
//! Each page used is one RGBA 512 x 504 image (its texels may come from more than 256 colors): a texel of color
//! 0x0000 is clear, every other opaque. The top bar's icon sprites (iconimg, the page's groups) and the items' own
//! drawing (cursor, prices) are not in it.

use ovol::format::Error;
use ovol::insert::Decided;
use title_disc::disc::DiscFiles;
use ovol::models::records::origin::Input;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Piece, Rect, Ui2d, menu_id};

use crate::gz;

/// The pictures.
pub const PICTURES: &str = "gtmenu/commonpic.dat";
/// Their index.
pub const PICTURE_INDEX: &str = "gtmenu/commonpic.idx";
/// The US pages.
pub const PAGES: &str = "gtmenu/usa/gtmenudat.dat";
/// Their index.
pub const PAGE_INDEX: &str = "gtmenu/usa/gtmenudat.idx";
/// The files the record is built from.
pub const INPUTS: [&str; 4] = [PAGES, PAGE_INDEX, PICTURES, PICTURE_INDEX];

/// The page size, pixels.
const W: usize = 512;
const H: usize = 504;

/// The record's content ID.
pub fn id() -> String {
    menu_id("gt2")
}

const fn r(x: u16, y: u16, w: u16, h: u16) -> Rect {
    Rect { x, y, w, h }
}

/// The pieces: role, page, rectangle of the composed 512 x 504 page.
const PIECES: [(&str, u32, Rect); 12] = [
    // License center (page 0x39E, picture 69): the five badges, and the page's content
    ("license.b", 0x39E, r(124, 178, 112, 78)),
    ("license.a", 0x39E, r(282, 178, 112, 78)),
    ("license.ic", 0x39E, r(57, 294, 122, 76)),
    ("license.ib", 0x39E, r(198, 294, 122, 76)),
    ("license.ia", 0x39E, r(340, 294, 122, 76)),
    ("tile.license_center", 0x39E, r(0, 80, 512, 320)),
    // GT Foundation (Go Race, page 0x364, picture 23)
    ("tile.events", 0x364, r(0, 64, 512, 336)),
    // My Home (page 0x397, picture 67)
    ("tile.home", 0x397, r(0, 64, 512, 336)),
    ("tile.garage", 0x397, r(0, 64, 512, 336)),
    // the city map (page 0, picture 440)
    ("tile.map", 0, r(0, 0, 512, 441)),
    // a dealer map (page 0x9A4, picture 307)
    ("tile.dealerships", 0x9A4, r(0, 0, 512, 400)),
    // the wheel shop (page 0x3B8, picture 127)
    ("tile.gt_auto", 0x3B8, r(0, 64, 512, 336)),
];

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

fn file(disc: &dyn DiscFiles, path: &str) -> Result<Vec<u8>, Error> {
    disc.file(path).ok_or_else(|| err(format!("{path}: not in this image")))
}

/// An index file's offsets (u32 count, count + 1 u32 offsets).
fn index(b: &[u8], what: &str) -> Result<Vec<u32>, Error> {
    let n = le32(b, 0).map_err(|e| err(format!("{what}: {}", e.0)))? as usize;
    (0..=n).map(|i| le32(b, 4 + 4 * i)).collect()
}

/// The PS1's VRAM, 1024 x 512 halfwords.
struct Vram(Vec<u16>);

impl Vram {
    fn new() -> Vram {
        Vram(vec![0; 1024 * 512])
    }
    /// Halfword rows of `w` from `data` to (x, y).
    fn load(&mut self, x: usize, y: usize, w: usize, h: usize, data: &[u8]) {
        for row in 0..h {
            for i in 0..w {
                let o = 2 * (row * w + i);
                if let (Some(b), Some(v)) = (
                    data.get(o..o + 2),
                    self.0.get_mut(((y + row) & 511) * 1024 + ((x + i) & 1023)),
                ) {
                    *v = u16::from_le_bytes([b[0], b[1]]);
                }
            }
        }
    }
    fn hw(&self, x: usize, y: usize) -> u16 {
        self.0[(y & 511) * 1024 + (x & 1023)]
    }
    /// The color of texel (u, v) of a 4- or 8-bit page at (tx, ty) with its CLUT at (cx, cy).
    #[allow(clippy::too_many_arguments)]
    fn texel(&self, tx: usize, ty: usize, bits: u8, u: usize, v: usize, cx: usize, cy: usize) -> u16 {
        if bits == 4 {
            let h = self.hw(tx + (u >> 2), ty + v);
            self.hw(cx + usize::from((h >> ((u & 3) * 4)) & 15), cy)
        } else {
            let h = self.hw(tx + (u >> 1), ty + v);
            self.hw(cx + usize::from((h >> ((u & 1) * 8)) & 255), cy)
        }
    }
}

fn rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    [e(c), e(c >> 5), e(c >> 10), 255]
}

/// A page being composed, RGBA.
struct Canvas(Vec<u8>);

impl Canvas {
    fn put(&mut self, x: usize, y: usize, c: [u8; 4]) {
        if x < W && y < H {
            let o = 4 * (y * W + x);
            self.0[o..o + 4].copy_from_slice(&c);
        }
    }
    /// One cell word (`labels`: a label tile, 4-bit; else a picture tile, 8-bit).
    fn cell(&mut self, vr: &Vram, a: u32, labels: bool, black_clear: bool) {
        let hi = a >> 16;
        if a & 0x80 != 0 {
            let col = (hi & 0x7FFF) as u16;
            if black_clear && col == 0 {
                return;
            }
            let (x, y) = (((a & 0x3F) << 4) as usize, ((a >> 5) & 0x7F8) as usize);
            for j in 0..8 {
                for i in 0..16 {
                    self.put(x + i, y + j, rgba(col));
                }
            }
            return;
        }
        let (x, y) = (((a & 0x7F) << 4) as usize, ((a >> 5) & 0x7F8) as usize);
        let (u, v) = (((hi << 4) & 0xF0) as usize, ((a >> 18) & 0xF8) as usize);
        let (tx, ty, bits, cx, cy) = if labels {
            let t = (a >> 27) as usize;
            (
                640 + ((hi as usize >> 4) & 1) * 64,
                256,
                4,
                576 + (t & 3) * 16,
                248 + ((t >> 2) & 7),
            )
        } else {
            let t = (a >> 28) as usize;
            (
                768 + ((hi as usize >> 4) & 1) * 128,
                ((hi as usize >> 10) & 1) * 256,
                8,
                (t & 1) * 256,
                504 + ((t >> 1) & 7),
            )
        };
        for j in 0..8 {
            for i in 0..16 {
                let c = vr.texel(tx, ty, bits, (u + i) & 255, (v + j) & 255, cx, cy);
                if c != 0 {
                    self.put(x + i, y + j, rgba(c));
                }
            }
        }
    }
}

/// A page's parts as ovl4's parser reads them (`800213B0`).
pub(crate) struct PageParts {
    /// The groups' sprite records (12 bytes each: x, y, u, v, w, h, tpage, CLUT word).
    pub sprites: Vec<[u8; 12]>,
    /// The tail's flags word.
    pub flags: u32,
    /// The commonpic picture under the page.
    pub picture: u32,
    /// Where the `GMLL` label layer starts.
    labels: usize,
}

/// Walks inflated page `b` (number `k`, for errors) to its tail.
pub(crate) fn page_parts(b: &[u8], k: usize) -> Result<PageParts, Error> {
    if b.get(..2) != Some(b"GM".as_slice()) {
        return Err(err(format!("page {k}: no GM")));
    }
    let mut sprites = Vec::new();
    let mut p = 8;
    for _ in 0..le32(b, 4)? {
        let (nrec, nit) = (usize::from(le16(b, p)?), usize::from(le16(b, p + 2)?));
        for i in 0..nrec {
            let o = p + 4 + 12 * i;
            let r = b
                .get(o..o + 12)
                .ok_or_else(|| err(format!("page {k}: a sprite past the end")))?;
            let mut s = [0u8; 12];
            s.copy_from_slice(r);
            sprites.push(s);
        }
        p += 4 + 12 * nrec + 76 * nit;
    }
    p += 4 + 76 * le32(b, p)? as usize;
    let (flags, picture) = (le32(b, p)?, le32(b, p + 8)?);
    Ok(PageParts {
        sprites,
        flags,
        picture,
        labels: p + 12,
    })
}

/// The menu archive on the disc: one language's pages and the shared pictures.
pub(crate) struct Archive<'a> {
    disc: &'a dyn DiscFiles,
    pages_file: String,
    pages: Vec<u32>,
    pictures: Vec<u32>,
}

impl<'a> Archive<'a> {
    /// The archive of language folder `lang` (`usa`, `fra`, `ger`, `ita`, `spa`).
    pub(crate) fn open(disc: &'a dyn DiscFiles, lang: &str) -> Result<Archive<'a>, Error> {
        let pages_file = format!("gtmenu/{lang}/gtmenudat.dat");
        let pages_index = format!("gtmenu/{lang}/gtmenudat.idx");
        Ok(Archive {
            disc,
            pages: index(&file(disc, &pages_index)?, &pages_index)?,
            pages_file,
            pictures: index(&file(disc, PICTURE_INDEX)?, PICTURE_INDEX)?,
        })
    }

    /// How many pages the language has.
    pub(crate) fn page_count(&self) -> usize {
        self.pages.len().saturating_sub(1)
    }

    /// How many pictures commonpic has.
    pub(crate) fn picture_count(&self) -> usize {
        self.pictures.len().saturating_sub(1)
    }

    /// Page `k`, inflated.
    pub(crate) fn page(&self, k: usize) -> Result<Vec<u8>, Error> {
        let f = &self.pages_file;
        let (Some(&a), Some(&b)) = (self.pages.get(k), self.pages.get(k + 1)) else {
            return Err(err(format!("{f}: no page {k}")));
        };
        let n = b
            .checked_sub(a)
            .ok_or_else(|| err(format!("{f}: page {k}: bad offsets")))? as usize;
        let raw = self
            .disc
            .range(f, u64::from(a & !3), n)
            .filter(|d| d.len() == n)
            .ok_or_else(|| err(format!("{f}: page {k} past the end")))?;
        gz::gunzip(&raw).map_err(|e| err(format!("{f}: page {k}: {}", e.0)))
    }

    /// Picture `k`, as stored.
    pub(crate) fn picture(&self, k: usize) -> Result<Vec<u8>, Error> {
        let (Some(&a), Some(&b)) = (self.pictures.get(k), self.pictures.get(k + 1)) else {
            return Err(err(format!("{PICTURES}: no picture {k}")));
        };
        let (a, b) = (a & !3, b & !3);
        let n = b
            .checked_sub(a)
            .ok_or_else(|| err(format!("{PICTURES}: picture {k}: bad offsets")))? as usize;
        let d = self
            .disc
            .range(PICTURES, u64::from(a), n)
            .filter(|d| d.len() == n)
            .ok_or_else(|| err(format!("{PICTURES}: picture {k} past the end")))?;
        if d.get(..4) != Some(b"GTMP".as_slice()) || d.len() < 0x4000 {
            return Err(err(format!("{PICTURES}: picture {k}: not a GTMP")));
        }
        Ok(d)
    }

    /// Picture `pic`'s CLUTs and pixels put in VRAM; its cell words.
    fn load_picture(&self, vr: &mut Vram, pic: usize) -> Result<Vec<u32>, Error> {
        let pd = self.picture(pic)?;
        vr.load(0, 504, 512, 8, &pd[0x1F84..0x3F84]);
        let pix = &pd[0x4000..];
        vr.load(768, 0, 256, pix.len() / 512, pix);
        (0..2016).map(|i| le32(&pd, 4 + 4 * i)).collect()
    }

    /// Picture `pic` alone, drawn as ovl4 draws a page's picture cells: RGBA, 512 x 504.
    pub(crate) fn compose_picture(&self, pic: usize) -> Result<Vec<u8>, Error> {
        let mut vr = Vram::new();
        let tiles = self.load_picture(&mut vr, pic)?;
        let mut cv = Canvas(vec![0; W * H * 4]);
        for &w in &tiles {
            cv.cell(&vr, w, false, false);
        }
        Ok(cv.0)
    }

    /// Page `k` drawn as ovl4 draws its picture and labels: (image, picture number).
    pub(crate) fn compose(&self, k: usize) -> Result<(Texture, u32), Error> {
        let b = self.page(k)?;
        let parts = page_parts(&b, k)?;
        let (flags, pic, ll) = (parts.flags, parts.picture, parts.labels);
        if b.get(ll..ll + 4) != Some(b"GMLL".as_slice()) {
            return Err(err(format!("page {k}: no GMLL")));
        }
        let nl = le32(&b, ll + 4)? as usize;
        let cells = (0..nl)
            .map(|i| le32(&b, ll + 8 + 4 * i))
            .collect::<Result<Vec<_>, _>>()?;
        let q = ll + 8 + 4 * nl;
        let ncell = le32(&b, q + 0x400)? as usize;
        let rows = ncell.div_ceil(32);
        let clut = b
            .get(q..q + 0x400)
            .ok_or_else(|| err(format!("page {k}: label CLUTs past the end")))?;
        let atlas_end = (q + 0x404 + rows * 8 * 256).min(b.len());
        let atlas = b.get(q + 0x404..atlas_end).unwrap_or_default();

        let mut vr = Vram::new();
        vr.load(576, 248, 64, 8, clut);
        vr.load(640, 256, 128, rows * 8, atlas);
        let tiles = self.load_picture(&mut vr, pic as usize)?;

        let mut cv = Canvas(vec![0; W * H * 4]);
        for &w in &tiles {
            cv.cell(&vr, w, false, false);
        }
        let black_clear = flags & (1 << 9) != 0;
        for &w in &cells {
            cv.cell(&vr, w, true, black_clear);
        }
        Ok((
            Texture {
                name: format!("{} page {k:#x} (picture {pic})", self.pages_file),
                width: W as u32,
                height: H as u32,
                mips: false,
                pixels: Pixels::Rgba8(cv.0),
            },
            pic,
        ))
    }
}

/// Pieces named by a picture catalog id ([`crate::pictures`]): role, catalog id. Each piece is the whole picture,
/// added as an image of its own. Adding a chosen picture is one line here, for example
/// `("tile.events", "commonpic#23")`; [`inputs`] then names the picture's file too.
pub const CATALOG_PIECES: [(&str, &str); 1] = [("tile.run_on_track", "course_map#37")];

/// GT Auto's dark photos, GT2's tune shop: role, commonpic picture. Each is the whole picture, with the buttons and dots
/// baked into it (cut out where it is drawn).
pub const SHOP_PICTURES: [(&str, u32); 9] = [
    ("shop.back-shop", SHOP_ICONS_PICTURE),
    ("shop.back-brakes", 84),
    ("shop.back-drivetrain", 88),
    ("shop.back-engine", 93),
    ("shop.back-muffler", 94),
    ("shop.back-others", 97),
    ("shop.back-suspension", 98),
    ("shop.back-tires", 102),
    ("shop.back-turbo", 104),
];
/// The picture of the tune shop's eight category icons.
const SHOP_ICONS_PICTURE: u32 = 151;
/// The icons in it, in its order.
pub const SHOP_ICONS: [(&str, Rect); 8] = [
    ("shop.icon-muffler", r(120, 195, 49, 59)),
    ("shop.icon-brakes", r(197, 195, 49, 60)),
    ("shop.icon-engine", r(275, 195, 48, 59)),
    ("shop.icon-drivetrain", r(350, 195, 49, 59)),
    ("shop.icon-turbo", r(120, 292, 49, 59)),
    ("shop.icon-suspension", r(197, 291, 49, 60)),
    ("shop.icon-tires", r(275, 291, 48, 60)),
    ("shop.icon-others", r(350, 291, 49, 60)),
];

/// The tune shop's photos and icons, for GT Auto.
fn shop(a: &Archive<'_>, images: &mut Vec<Texture>, pieces: &mut Vec<Piece>) -> Result<(), Error> {
    for (role, pic) in SHOP_PICTURES {
        let image = images.len() as u32;
        images.push(Texture {
            name: format!("commonpic#{pic} ({PICTURES})"),
            width: W as u32,
            height: H as u32,
            mips: false,
            pixels: Pixels::Rgba8(a.compose_picture(pic as usize)?),
        });
        let mut piece = |name: &str, rect: Rect| pieces.push(Piece { name: name.into(), image, palette: 0, rect });
        piece(role, r(0, 0, W as u16, H as u16));
        if pic == SHOP_ICONS_PICTURE {
            for (name, rect) in SHOP_ICONS {
                piece(name, rect);
            }
        }
    }
    Ok(())
}

/// GT2's menu art from the disc: the pages of [`PIECES`] composed, the pieces cropping them, the pictures of
/// [`CATALOG_PIECES`], the Arcade Mode art ([`crate::arcadeart`]), then the tune shop's ([`SHOP_PICTURES`]).
/// `decided` names the makers (their logos).
pub fn build(disc: &dyn DiscFiles, decided: &Decided) -> Result<Ui2d, Error> {
    build_with(disc, &CATALOG_PIECES, decided)
}

/// [`build`] with `catalog` in place of [`CATALOG_PIECES`] (role, picture catalog id).
pub fn build_with(disc: &dyn DiscFiles, catalog: &[(&str, &str)], decided: &Decided) -> Result<Ui2d, Error> {
    let a = Archive::open(disc, "usa")?;
    let mut images = Vec::new();
    let mut done: Vec<(u32, u32)> = Vec::new();
    let mut pieces = Vec::new();
    for (role, page, rect) in PIECES {
        let image = match done.iter().find(|(p, _)| *p == page) {
            Some(&(_, i)) => i,
            None => {
                let (t, _) = a.compose(page as usize)?;
                images.push(t);
                let i = (images.len() - 1) as u32;
                done.push((page, i));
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
    let pictures = crate::pictures::Pictures::new(disc);
    for (role, cid) in catalog {
        let p = pictures.picture(cid)?;
        let (w, h) = (
            u16::try_from(p.width).map_err(|_| err(format!("{cid}: too wide")))?,
            u16::try_from(p.height).map_err(|_| err(format!("{cid}: too tall")))?,
        );
        images.push(Texture {
            name: format!("{cid} ({})", crate::pictures::source_of(cid)?),
            width: p.width,
            height: p.height,
            mips: false,
            pixels: Pixels::Rgba8(p.rgba),
        });
        pieces.push(Piece {
            name: role.to_string(),
            image: (images.len() - 1) as u32,
            palette: 0,
            rect: r(0, 0, w, h),
        });
    }
    crate::arcadeart::add(disc, &mut images, &mut pieces, decided)?;
    shop(&a, &mut images, &mut pieces)?;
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
    let mut names: Vec<String> = INPUTS.iter().map(|n| n.to_string()).collect();
    for n in crate::arcadeart::INPUTS {
        if !names.iter().any(|x| x == n) {
            names.push(n.to_string());
        }
    }
    for (_, cid) in CATALOG_PIECES {
        if let Ok(s) = crate::pictures::source_of(cid)
            && !names.contains(&s)
        {
            names.push(s);
        }
    }
    names.into_iter().map(|name| Input { name, sha: None }).collect()
}
