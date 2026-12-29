//! A course's AI lines from its `crs/<name>.ad`.
//!
//! `ADLN` at 0x80; at 0x80 + 0x30 eight u32 offsets (from 0x80, 0 = none) of the lines by kind (6 the racing line, 1
//! and 2 the passing lines, 3 and 4 the pit lines, as GT2 and GT3). A line: a 0x40-byte header (u32 n first), then
//! n nodes of 0x40 bytes: +0x04 f32 x, +0x08 f32 z (GT3's AI frame: x = -course x), +0x18 f32 the signed arc radius
//! (0 = straight), +0x24 f32 the heading (radians); a node's radius and heading are those of the span starting at it.

use ovol::format::Error;

use crate::draw::mdls::{f32at, u32at};

/// One node, as the file holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdNode {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    pub heading: f32,
}

/// The lines by kind, in kind order (empty lines left out).
pub fn lines(d: &[u8]) -> Result<Vec<(u8, Vec<AdNode>)>, Error> {
    let e = |x: Error| Error(format!(".ad: {}", x.0));
    if d.get(0x80..0x84) != Some(b"ADLN".as_slice()) {
        return Err(Error(".ad: no ADLN at 0x80".into()));
    }
    let f = |o: usize| f32at(d, o).map_err(e);
    let mut out = Vec::new();
    for k in 0..8u8 {
        let o = u32at(d, 0x80 + 0x30 + 4 * usize::from(k)).map_err(e)? as usize;
        if o == 0 {
            continue;
        }
        let a = 0x80 + o;
        let n = u32at(d, a).map_err(e)? as usize;
        let mut v = Vec::with_capacity(n.min(1 << 16));
        for i in 0..n {
            let r = a + 0x40 + 0x40 * i;
            v.push(AdNode {
                x: f(r + 0x04)?,
                z: f(r + 0x08)?,
                radius: f(r + 0x18)?,
                heading: f(r + 0x24)?,
            });
        }
        if !v.is_empty() {
            out.push((k, v));
        }
    }
    Ok(out)
}
