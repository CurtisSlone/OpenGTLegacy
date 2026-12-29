//! The car's wheels as GT2 builds them at load: the tread templates in the executable, scaled by the tire size,
//! and the hub quads.

use ovol::format::Error;

use super::cdo::Rd;
use crate::program::Build;

/// The three tread templates, per LOD: strips of items; an item is two vertices A, B as the s16 words
/// {Ax, Ay, Az, Bz, Bx, By} (resident 80066E08).
pub type Templates = [Vec<Vec<[i16; 6]>>; 3];

/// Template addresses and sizes in the US Simulation executable (resident `80091368`, `80091570`,
/// `80091688`).
const TEMPLATES: [(u32, usize); 3] = [(0x8009_1368, 0x208), (0x8009_1570, 0x118), (0x8009_1688, 0xE0)];
/// The strip item counts of the three templates (a structure check).
const SHAPES: [&[usize]; 3] = [&[17, 17, 8], &[9, 9, 4], &[7, 7, 3]];

/// Reads the templates out of a PS-X EXE.
pub fn templates(exe: &[u8]) -> Result<Templates, Error> {
    templates_of(exe, crate::program::build(exe)?)
}

/// The templates at the places `build` has them; an error when no templates are there.
pub fn templates_of(exe: &[u8], build: Build) -> Result<Templates, Error> {
    let r = Rd(exe);
    if exe.get(..8) != Some(b"PS-X EXE".as_slice()) {
        return Err(Error("not a PS-X EXE".into()));
    }
    let (t_addr, t_size) = (r.u32(0x18)?, r.u32(0x1C)? as usize);
    let mut lods: Templates = Default::default();
    for (k, &(named, size)) in TEMPLATES.iter().enumerate() {
        let addr = build.exe(named);
        if addr < t_addr || (addr - t_addr) as usize + size > t_size {
            return Err(Error(format!(
                "the wheel template at {addr:#x} is outside the executable's text"
            )));
        }
        let base = 0x800 + (addr - t_addr) as usize;
        let mut o = base;
        loop {
            let n = r.i32(o)?;
            o += 4;
            if n == 0 {
                break;
            }
            if !(1..=64).contains(&n) || o + 12 * n as usize > base + size {
                return Err(Error(format!(
                    "the wheel template at {addr:#x} does not parse (strip of {n})"
                )));
            }
            let strip = (0..n as usize)
                .map(|i| {
                    let mut item = [0i16; 6];
                    for (j, x) in item.iter_mut().enumerate() {
                        *x = r.i16(o + 12 * i + 2 * j)?;
                    }
                    Ok(item)
                })
                .collect::<Result<Vec<_>, Error>>()?;
            lods[k].push(strip);
            o += 12 * n as usize;
        }
        let shape: Vec<usize> = lods[k].iter().map(Vec::len).collect();
        if shape != SHAPES[k] {
            return Err(Error(format!(
                "the wheel template at {addr:#x} has strips {shape:?}, expected {:?}",
                SHAPES[k]
            )));
        }
    }
    Ok(lods)
}

/// The tire `80061218` scales the templates by: radius, width, the hub radius as a 4.12 fraction of the
/// radius, the hub's inset from the outer face (1/4096 m).
#[derive(Clone, Copy, Debug)]
pub struct Tire {
    pub radius: i16,
    pub width: i16,
    pub ratio: i16,
    pub inset: i16,
}

impl Tire {
    /// The garage's wheels (resident 80061414): the model's menu radius and width, ratio 0xC00, inset 0x7A.
    pub fn menu(radius: u16, width: u16) -> Tire {
        Tire {
            radius: radius as i16,
            width: width as i16,
            ratio: 0xC00,
            inset: 0x7A,
        }
    }
    /// The hub quad's half size.
    pub fn hub_half(&self) -> i32 {
        (i32::from(self.radius) * i32::from(self.ratio)) >> 12
    }
    /// The hub plane.
    pub fn hub_z(&self) -> i32 {
        (i32::from(self.width) >> 1) - i32::from(self.inset)
    }
}

/// A strip item scaled: vertices A and B.
pub type Item = ([i16; 3], [i16; 3]);

/// One LOD's tread strips scaled as 80061108 does it (s16 results): x, y by the radius, z by the width; the
/// first strip's inner ring by the hub's half size (that strip is the outer sidewall).
pub fn scale_strips(t: &[Vec<[i16; 6]>], ty: &Tire) -> Vec<Vec<Item>> {
    let (sx, sy) = (i32::from(ty.radius), i32::from(ty.width));
    let mut sz = (sx * i32::from(ty.ratio)) >> 12;
    let m = |a: i16, s: i32| ((i32::from(a) * s) >> 12) as i16;
    let mut out = Vec::new();
    for strip in t {
        out.push(
            strip
                .iter()
                .map(|s| {
                    (
                        [m(s[0], sx), m(s[1], sx), m(s[2], sy)],
                        [m(s[4], sz), m(s[5], sz), m(s[3], sy)],
                    )
                })
                .collect(),
        );
        sz = sx;
    }
    out
}
