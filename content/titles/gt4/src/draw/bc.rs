//! Textures of more than 256 colors: BC blocks as legacy's converter made them (engine-content `bc_encode`): the
//! picture padded to a multiple of 4 each way with its edge texels, then `block_compression` 0.11's CPU encoder,
//! BC4 for a gray opaque picture, else BC7 with the `alpha_fast` settings.

use block_compression::{BC7Settings, CompressionVariant, encode::compress_rgba8};
use ovol::models::records::texture::{BcFormat, Pixels};

/// The texels of a `w` x `h` RGBA picture of more than 256 colors (`gray`: one channel, opaque). A picture whose
/// size does not match its bytes is kept as RGBA.
pub fn pixels(w: u32, h: u32, rgba: &[u8], gray: bool) -> Pixels {
    let (wu, hu) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgba.len() != wu * hu * 4 {
        return Pixels::Rgba8(rgba.to_vec());
    }
    let (pw, ph) = (w.div_ceil(4) * 4, h.div_ceil(4) * 4);
    let mut pad = vec![0u8; pw as usize * ph as usize * 4];
    for (y, row) in pad.chunks_exact_mut(pw as usize * 4).enumerate() {
        let sy = y.min(hu - 1);
        for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let s = (sy * wu + x.min(wu - 1)) * 4;
            p.copy_from_slice(&rgba[s..s + 4]);
        }
    }
    let (format, variant) = if gray {
        (BcFormat::Bc4, CompressionVariant::BC4)
    } else {
        (BcFormat::Bc7, CompressionVariant::BC7(BC7Settings::alpha_fast()))
    };
    let mut blocks = vec![0u8; variant.blocks_byte_size(pw, ph)];
    compress_rgba8(variant, &pad, &mut blocks, pw, ph, pw * 4);
    Pixels::Bc { format, blocks }
}

#[cfg(test)]
mod tests;
