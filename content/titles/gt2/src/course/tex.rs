//! A course's textures: its `.trp` TIMs uploaded into VRAM, each (texture page, palette) the course draws with
//! read out as a 256 x 256 RGBA page, and the pages folded into the course's [`TexSet`]: the same page under
//! several palettes as one index image with a palette each ([`fold`]), in page-name order; every other page on its
//! own (a palette when it has at most 256 colors, else RGBA8).

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::models::records::texture::{TexRef, Texture};

use crate::draw::car::fold;
use crate::draw::cdo::Rd;

/// VRAM: 1024 x 512 halfwords.
pub struct Vram {
    m: Vec<u16>,
}

impl Default for Vram {
    fn default() -> Self {
        Vram { m: vec![0; 1024 * 512] }
    }
}

fn block(r: &Rd, o: usize) -> Result<([u16; 4], Vec<u16>, usize), Error> {
    let (x, y, w, h) = (r.u16(o + 4)?, r.u16(o + 6)?, r.u16(o + 8)?, r.u16(o + 10)?);
    let n = usize::from(w) * usize::from(h);
    let data = (0..n).map(|i| r.u16(o + 12 + 2 * i)).collect::<Result<Vec<_>, _>>()?;
    Ok(([x, y, w, h], data, o + 12 + 2 * n))
}

impl Vram {
    fn upload(&mut self, at: [u16; 4], data: &[u16]) {
        let [bx, by, w, h] = at.map(usize::from);
        for yy in 0..h {
            for xx in 0..w {
                let (x, y) = ((bx + xx) & 1023, (by + yy) & 511);
                self.m[y * 1024 + x] = data[yy * w + xx];
            }
        }
    }

    /// VRAM with a `.trp`'s TIMs uploaded (a count, then the TIMs, each padded to 4 bytes).
    pub fn of_trp(d: &[u8]) -> Result<Vram, Error> {
        let r = &Rd(d);
        let n = r.u32(0)? as usize;
        if n > 4096 {
            return Err(Error(format!("trp: {n} TIMs")));
        }
        let mut v = Vram::default();
        let mut o = 4;
        for _ in 0..n {
            if r.u32(o)? & 0xFF != 0x10 {
                return Err(Error(format!("trp: no TIM at {o:#x}")));
            }
            let flags = r.u32(o + 4)?;
            let mut p = o + 8;
            if flags & 8 != 0 {
                let (at, data, e) = block(r, p)?;
                v.upload(at, &data);
                p = e;
            }
            let (at, data, e) = block(r, p)?;
            v.upload(at, &data);
            o = ((e + 3) & !3).min(d.len());
        }
        Ok(v)
    }

    fn at(&self, x: usize, y: usize) -> u16 {
        self.m[(y & 511) * 1024 + (x & 1023)]
    }

    /// A 256 x 256 texture page seen through `clut` (GPU tpage and clut words), RGBA ([`rgba`]).
    pub fn page(&self, tpage: u16, clut: u16) -> Vec<u8> {
        self.page16(tpage, clut).into_iter().flat_map(rgba).collect()
    }

    /// A 256 x 256 texture page seen through `clut`, as the GPU looks it up (15-bit color and STP).
    pub fn page16(&self, tpage: u16, clut: u16) -> Vec<u16> {
        let px = (tpage as usize & 15) * 64;
        let py = ((tpage as usize >> 4) & 1) * 256;
        let depth = (tpage >> 7) & 3;
        let (cx, cy) = ((clut as usize & 63) * 16, (clut as usize >> 6) & 511);
        let mut out = Vec::with_capacity(256 * 256);
        for v in 0..256 {
            for u in 0..256 {
                let c = match depth {
                    0 => {
                        let hw = self.at(px + u / 4, py + v);
                        self.at(cx + ((hw >> (4 * (u % 4))) & 15) as usize, cy)
                    }
                    1 => {
                        let hw = self.at(px + u / 2, py + v);
                        self.at(cx + ((hw >> (8 * (u % 2))) & 255) as usize, cy)
                    }
                    _ => self.at(px + u, py + v),
                };
                out.push(c);
            }
        }
        out
    }
}

/// A 15-bit color and its STP bit as RGBA: 0x0000 (transparent on the PS1) alpha 0, STP set alpha 128, else 255.
pub fn rgba(c: u16) -> [u8; 4] {
    let e = |x: u16| ((x << 3) | (x >> 2)) as u8;
    let a = if c == 0 {
        0
    } else if c & 0x8000 != 0 {
        128
    } else {
        255
    };
    [e(c & 31), e((c >> 5) & 31), e((c >> 10) & 31), a]
}

/// A drawn image: its name (`pages/tp000c_c7ce5.png`: the page and palette it shows) and its pixels.
pub struct Image {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The page name of a page image (`pages/tp000c_c7ce5.png` -> `pages/tp000c`): the same page under another
/// palette folds with it.
fn page_key(name: &str) -> Option<&str> {
    let stem = name.strip_suffix(".png")?;
    let (page, clut) = stem.rsplit_once("_c")?;
    clut.chars().all(|c| c.is_ascii_hexdigit()).then_some(page)
}

/// The view's page image name of (tpage, clut).
pub fn page_name(tpage: u16, clut: u16) -> String {
    format!("pages/tp{tpage:04x}_c{clut:04x}.png")
}

/// The images folded into textures: each page's images together (in page-name order), the rest one by one in
/// image order. Returns the textures and, per image, where it went.
pub fn textures(images: &[Image]) -> (Vec<Texture>, Vec<TexRef>) {
    let mut by_page: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (t, i) in images.iter().enumerate() {
        if let Some(k) = page_key(&i.name) {
            by_page.entry(k).or_default().push(t);
        }
    }
    let mut map: Vec<Option<TexRef>> = vec![None; images.len()];
    let mut out: Vec<Texture> = Vec::new();
    for g in by_page.into_values().filter(|g| g.len() > 1) {
        let (w, h) = (images[g[0]].width, images[g[0]].height);
        if g.iter().any(|&t| (images[t].width, images[t].height) != (w, h)) {
            continue;
        }
        let px = |v: usize, x: u32, y: u32| -> [u8; 4] {
            let o = ((y * w + x) * 4) as usize;
            let p = &images[g[v]].rgba[o..o + 4];
            [p[0], p[1], p[2], p[3]]
        };
        if let Some(pixels) = fold(w, h, g.len(), px) {
            let texture = out.len() as u32;
            out.push(Texture {
                name: format!("fold of {}", g.len()),
                width: w,
                height: h,
                mips: true,
                pixels,
            });
            for (k, &t) in g.iter().enumerate() {
                map[t] = Some(TexRef {
                    texture,
                    palette: k as u16,
                });
            }
        }
    }
    for (t, i) in images.iter().enumerate() {
        if map[t].is_some() {
            continue;
        }
        map[t] = Some(TexRef {
            texture: out.len() as u32,
            palette: 0,
        });
        out.push(crate::draw::car::single(
            &format!("texture {t}"),
            i.width,
            i.height,
            &i.rgba,
        ));
    }
    (
        out,
        map.into_iter()
            .map(|m| m.unwrap_or(TexRef { texture: 0, palette: 0 }))
            .collect(),
    )
}
