//! Decodes a stored texture to RGBA8. In: a `Texture` record (RGBA8, 4 or 8 bit palette indices, or BC1, BC4 or
//! BC7 blocks) and a palette number. Out: an [`Image`] of the texture's size, or an error text when the record's
//! sizes do not agree. A palette number past the texture's palettes reads palette 0; a texel index past its
//! palette is transparent; both are noted in the [`Report`].

use engine_render::Image;
use ovol::models::records::texture::{BcFormat, Pixels, Texture};

use crate::drawable::Report;

/// A texture through one palette as RGBA8 (viewers, checks), with what the decode noted.
pub fn texture_image(t: &Texture, palette: u16) -> Result<(Image, Report), String> {
    let mut r = Report::default();
    decode(t, palette, &mut r).map(|i| (i, r))
}

/// A texture through one palette as RGBA8, None where it does not decode (the course look's sky reading).
pub(crate) fn decode_quiet(t: &Texture, palette: u16) -> Option<Image> {
    decode(t, palette, &mut Report::default()).ok()
}

/// A texture through one palette as RGBA8; what the decode had to assume goes to `report`.
pub(in crate::convert) fn decode(t: &Texture, palette: u16, report: &mut Report) -> Result<Image, String> {
    let (w, h) = (t.width, t.height);
    if w == 0 || h == 0 {
        return Err(format!("{}: size {w}x{h}", t.name));
    }
    let n = (w * h) as usize;
    let rgba = match &t.pixels {
        Pixels::Rgba8(b) => {
            if b.len() != n * 4 {
                return Err(format!("{}: {} RGBA bytes for {w}x{h}", t.name, b.len()));
            }
            b.clone()
        }
        Pixels::Palette {
            bits,
            indices,
            palettes,
        } => {
            let pal = match palettes.get(palette as usize) {
                Some(p) => p,
                None => {
                    report.note("palette past the texture's palettes: palette 0");
                    palettes.first().ok_or_else(|| format!("{}: no palette", t.name))?
                }
            };
            let stride = (w as usize * *bits as usize).div_ceil(8);
            if indices.len() < stride * h as usize {
                return Err(format!(
                    "{}: {} index bytes for {w}x{h} at {bits} bits",
                    t.name,
                    indices.len()
                ));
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
                    match pal.get(i as usize) {
                        Some(c) => out.extend_from_slice(c),
                        None => {
                            report.note("texel index past its palette: transparent");
                            out.extend_from_slice(&[0, 0, 0, 0]);
                        }
                    }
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
            if blocks.len() != bw * bh * size {
                return Err(format!("{}: {} BC bytes for {w}x{h} {format:?}", t.name, blocks.len()));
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
                            // a gray, opaque picture (the titles' installers use BC4 for one channel)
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
    Ok(Image {
        width: w,
        height: h,
        rgba,
    })
}

#[cfg(test)]
mod tests;
