//! Texture regions decoded to RGBA in memory, only to identify the same image across courses (a hash) and to draw
//! the review sheets. No pixels are written into the catalog.

use ovol::models::records::texture::{BcFormat, Pixels, Texture};
use xxhash_rust::xxh3::xxh3_64;

/// An RGBA8 picture.
#[derive(Clone, Debug)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Rgba {
    pub fn new(w: u32, h: u32, fill: [u8; 4]) -> Rgba {
        Rgba {
            w,
            h,
            px: fill.repeat((w * h) as usize),
        }
    }

    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * self.w + x) * 4) as usize;
        [self.px[o], self.px[o + 1], self.px[o + 2], self.px[o + 3]]
    }

    pub fn set(&mut self, x: u32, y: u32, c: [u8; 4]) {
        if x < self.w && y < self.h {
            let o = ((y * self.w + x) * 4) as usize;
            self.px[o..o + 4].copy_from_slice(&c);
        }
    }

    /// The rectangle [x0, y0, x1, y1) (clamped).
    pub fn crop(&self, r: [u32; 4]) -> Rgba {
        let (x0, y0) = (r[0].min(self.w), r[1].min(self.h));
        let (x1, y1) = (r[2].clamp(x0, self.w), r[3].clamp(y0, self.h));
        let mut out = Rgba::new((x1 - x0).max(1), (y1 - y0).max(1), [0, 0, 0, 0]);
        for y in y0..y1 {
            for x in x0..x1 {
                out.set(x - x0, y - y0, self.at(x, y));
            }
        }
        out
    }

    /// Scaled by nearest so the longer side is at most `max` (never up).
    pub fn thumb(&self, max: u32) -> Rgba {
        let s = (max as f64 / self.w.max(self.h) as f64).min(1.0);
        let (w, h) = (
            ((self.w as f64 * s).round() as u32).max(1),
            ((self.h as f64 * s).round() as u32).max(1),
        );
        let mut out = Rgba::new(w, h, [0, 0, 0, 0]);
        for y in 0..h {
            for x in 0..w {
                let sx = ((x as f64 + 0.5) / s) as u32;
                let sy = ((y as f64 + 0.5) / s) as u32;
                out.set(x, y, self.at(sx.min(self.w - 1), sy.min(self.h - 1)));
            }
        }
        out
    }

    /// Identity of the picture: its size and texels.
    pub fn hash(&self) -> u64 {
        let mut b = Vec::with_capacity(self.px.len() + 8);
        b.extend_from_slice(&self.w.to_le_bytes());
        b.extend_from_slice(&self.h.to_le_bytes());
        b.extend_from_slice(&self.px);
        xxh3_64(&b)
    }

    /// The share of texels with alpha under 128.
    pub fn clear_share(&self) -> f64 {
        let n = (self.w * self.h).max(1) as f64;
        self.px.chunks_exact(4).filter(|p| p[3] < 128).count() as f64 / n
    }

    /// The mean color.
    pub fn mean(&self) -> [u8; 3] {
        let mut acc = [0u64; 3];
        let mut n = 0u64;
        for p in self.px.chunks_exact(4).filter(|p| p[3] >= 128) {
            for k in 0..3 {
                acc[k] += u64::from(p[k]);
            }
            n += 1;
        }
        acc.map(|a| (a / n.max(1)) as u8)
    }
}

/// A texture decoded with one palette (palette textures) or as is.
pub fn decode(t: &Texture, palette: u16) -> Result<Rgba, String> {
    let (w, h) = (t.width, t.height);
    let n = (w as usize) * (h as usize);
    let px = match &t.pixels {
        Pixels::Rgba8(b) => {
            if b.len() < n * 4 {
                return Err(format!("{}: short RGBA", t.name));
            }
            b[..n * 4].to_vec()
        }
        Pixels::Palette {
            bits,
            indices,
            palettes,
        } => {
            let pal = palettes
                .get(palette as usize)
                .or_else(|| palettes.first())
                .ok_or_else(|| format!("{}: no palette", t.name))?;
            let stride = (w as usize * *bits as usize).div_ceil(8);
            if indices.len() < stride * h as usize {
                return Err(format!("{}: short index image", t.name));
            }
            let mut out = Vec::with_capacity(n * 4);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let i = match bits {
                        4 => {
                            let b = indices[y * stride + x / 2];
                            if x % 2 == 0 { b & 15 } else { b >> 4 }
                        }
                        8 => indices[y * stride + x],
                        b => return Err(format!("{}: {b} bits a texel", t.name)),
                    };
                    out.extend_from_slice(pal.get(i as usize).unwrap_or(&[0, 0, 0, 0]));
                }
            }
            out
        }
        Pixels::Bc { format, blocks } => {
            let (bw, bh) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
            let size = match format {
                BcFormat::Bc1 | BcFormat::Bc4 => 8,
                BcFormat::Bc7 => 16,
            };
            if blocks.len() < bw * bh * size {
                return Err(format!("{}: short BC blocks", t.name));
            }
            let mut out = vec![0u8; n * 4];
            let mut px = [0u8; 64];
            let mut r8 = [0u8; 16];
            for by in 0..bh {
                for bx in 0..bw {
                    let b = &blocks[(by * bw + bx) * size..][..size];
                    match format {
                        BcFormat::Bc1 => block_compression::decode::decode_block_bc1(b, &mut px, 16),
                        BcFormat::Bc7 => block_compression::decode::decode_block_bc7(b, &mut px, 16),
                        BcFormat::Bc4 => {
                            block_compression::decode::decode_block_bc4(b, &mut r8, 4);
                            for k in 0..16 {
                                px[k * 4..k * 4 + 4].copy_from_slice(&[r8[k], r8[k], r8[k], 255]);
                            }
                        }
                    }
                    for yy in 0..4 {
                        for xx in 0..4 {
                            let (x, y) = (bx * 4 + xx, by * 4 + yy);
                            if x < w as usize && y < h as usize {
                                let o = (y * w as usize + x) * 4;
                                out[o..o + 4].copy_from_slice(&px[(yy * 4 + xx) * 4..][..4]);
                            }
                        }
                    }
                }
            }
            out
        }
    };
    Ok(Rgba { w, h, px })
}

/// PNG out.
pub fn save_png(path: &std::path::Path, img: &Rgba) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), img.w, img.h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| format!("{}: {e}", path.display()))?;
    w.write_image_data(&img.px)
        .map_err(|e| format!("{}: {e}", path.display()))
}
