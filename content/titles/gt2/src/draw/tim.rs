//! PS1 TIM images (4- and 8-bit with a CLUT), read only, and GT2's `GT-ARC` archives that hold them
//! (`crstim.arc`: `"@(#)GT-ARC"`, u16 1, u16 count, count x {offset, size, size}, the TIMs).

use ovol::format::Error;

use super::cdo::Rd;

/// A TIM: bits per texel, size, texel indices, and its first CLUT row.
#[derive(Clone, Debug)]
pub struct Tim {
    pub bpp: u32,
    pub width: u32,
    pub height: u32,
    /// Texel indices, rows top to bottom (4 and 8 bit; empty for 16 and 24 bit).
    pub indices: Vec<u8>,
    /// The CLUT's halfwords (None: no CLUT).
    pub clut: Option<Vec<u16>>,
    /// The CLUT block's width in halfwords (0: no CLUT).
    pub clut_width: u16,
    /// The image block's halfwords, rows top to bottom (any depth).
    pub halfwords: Vec<u16>,
    /// The image block's width in halfwords.
    pub block_width: u16,
    /// Where the TIM ends (past its image block's halfwords).
    pub end: usize,
}

/// A TIM block: (width, height) in halfwords, the halfwords, and where the next block starts.
type Block = ((u16, u16), Vec<u16>, usize);

fn block(r: &Rd, o: usize) -> Result<Block, Error> {
    let (w, h) = (r.u16(o + 8)?, r.u16(o + 10)?);
    let n = usize::from(w) * usize::from(h);
    let data = (0..n).map(|i| r.u16(o + 12 + 2 * i)).collect::<Result<Vec<_>, _>>()?;
    Ok(((w, h), data, o + 12 + 2 * n))
}

/// Reads the TIM at `o`.
pub fn parse(d: &[u8], o: usize) -> Result<Tim, Error> {
    let r = Rd(d);
    if r.u32(o)? & 0xFF != 0x10 {
        return Err(Error(format!("no TIM at {o:#x}")));
    }
    let flags = r.u32(o + 4)?;
    let mut p = o + 8;
    let (clut, clut_width) = if flags & 8 != 0 {
        let ((cw, _), c, e) = block(&r, p)?;
        p = e;
        (Some(c), cw)
    } else {
        (None, 0)
    };
    let ((w, h), data, end) = block(&r, p)?;
    let bpp = match flags & 7 {
        0 => 4,
        1 => 8,
        2 => 16,
        _ => 24,
    };
    let mut indices = Vec::new();
    match bpp {
        4 => {
            for hw in &data {
                indices.extend((0..4).map(|k| ((hw >> (4 * k)) & 15) as u8));
            }
        }
        8 => {
            for hw in &data {
                indices.extend([*hw as u8, (hw >> 8) as u8]);
            }
        }
        // 16 and 24 bit: no indices (not read by the car and course drawing)
        _ => {}
    }
    Ok(Tim {
        bpp,
        width: u32::from(w) * 16 / bpp,
        height: u32::from(h),
        indices,
        clut,
        clut_width,
        halfwords: data,
        block_width: w,
        end,
    })
}

/// A TIM color as RGBA: 0x0000 transparent, the STP bit half alpha.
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

impl Tim {
    /// The texels through the first CLUT row as RGBA rows (no CLUT: a gray ramp).
    pub fn rgba(&self) -> Vec<u8> {
        let n = if self.bpp == 4 { 16 } else { 256 };
        let pal: Vec<[u8; 4]> = match &self.clut {
            Some(c) => (0..n).map(|i| rgba(c.get(i).copied().unwrap_or(0))).collect(),
            None => (0..n)
                .map(|i| {
                    let g = (i * 255 / (n - 1)) as u8;
                    [g, g, g, 255]
                })
                .collect(),
        };
        self.indices.iter().flat_map(|&i| pal[usize::from(i)]).collect()
    }
}

/// The TIMs of a `GT-ARC` archive, in order.
pub fn gt_arc(d: &[u8]) -> Result<Vec<Tim>, Error> {
    if d.get(..10) != Some(b"@(#)GT-ARC".as_slice()) {
        return Err(Error("no GT-ARC tag".into()));
    }
    let r = Rd(d);
    let n = usize::from(r.u16(14)?);
    (0..n).map(|i| parse(d, r.u32(16 + 12 * i)? as usize)).collect()
}
