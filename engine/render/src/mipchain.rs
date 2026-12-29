//! The CPU mip chain: a 2 x 2 box in linear light (the GPU mip pass, `wgpu_mips.rs`, gives the same texels).

use crate::scene::Image;

/// sRGB code -> linear light, per 8-bit code.
pub(crate) fn srgb_to_linear_table() -> &'static [f32; 256] {
    static T: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}

/// Linear light -> the nearest sRGB code.
pub(crate) fn linear_to_srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let e = if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (e * 255.0 + 0.5) as u8
}

/// How many levels a whole mip chain of a `w` x `h` image has (down to 1 x 1).
pub(crate) fn mip_count(mut w: u32, mut h: u32) -> usize {
    let mut n = 1;
    while (w, h) != (1, 1) {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        n += 1;
    }
    n
}

/// A box-filtered mip chain down to 1 x 1 (the GPU mip pass, `wgpu_mips.rs`, gives the same texels), the colors
/// averaged in linear light (a gamma-space average darkens fine bright detail, such as road lines, in the
/// distance), the alpha as stored.
pub fn mip_chain(image: &Image) -> Vec<Image> {
    let mut out = vec![image.clone()];
    loop {
        let p = &out[out.len() - 1];
        if (p.width, p.height) == (1, 1) {
            break;
        }
        let (w, h) = ((p.width / 2).max(1), (p.height / 2).max(1));
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // rows split over a few threads for the large levels (each row is computed alone: the same bytes; on this
        // thread alone when no other can start)
        let threads = if w * h >= 128 * 128 {
            engine_core::par::threads(4)
        } else {
            1
        };
        let per = (h as usize).div_ceil(threads) * (w * 4) as usize;
        // a thread that cannot start leaves its rows to the others (the calling thread at least)
        let parts: Vec<(usize, &mut [u8])> = rgba.chunks_mut(per).enumerate().collect();
        engine_core::par::each(parts, threads, |(k, part)| {
            let y0 = (k * per / (w * 4) as usize) as u32;
            mip_rows(p, w, y0, part);
        });
        out.push(Image {
            width: w,
            height: h,
            rgba,
        });
    }
    out
}

/// Rows `y0..` of the level below `p` (`w` wide) into `part`.
pub(crate) fn mip_rows(p: &Image, w: u32, y0: u32, part: &mut [u8]) {
    let lin = srgb_to_linear_table();
    for (i, px) in part.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % w, y0 + i as u32 / w);
        for (ch, out) in px.iter_mut().enumerate() {
            let ch = ch as u32;
            let mut s = 0u32;
            let mut l = 0.0f32;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let sx = (2 * x + dx).min(p.width - 1);
                let sy = (2 * y + dy).min(p.height - 1);
                let v = p.rgba[((sy * p.width + sx) * 4 + ch) as usize];
                s += v as u32;
                l += lin[v as usize];
            }
            *out = if ch == 3 {
                (s / 4) as u8
            } else {
                linear_to_srgb(l * 0.25)
            };
        }
    }
}
