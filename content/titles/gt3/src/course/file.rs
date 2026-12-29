//! A GT3 course file (`courses/EU/<name>`, inflated): the slot table of section
//! offsets, the drivable road (`GTRW`, slot 0x70) and the AI lines (slot 0x7C). Read only: every read is
//! bounds-checked, a file that does not follow the layout is an error.

use ovol::format::Error;

use crate::draw::files::Rd;

/// The slot table: 0x00..0xA8, one u32 file offset per slot (0 = absent).
pub const SLOTS: usize = 0xA8 / 4;
/// The course model (`GTM1`).
pub const SLOT_COURSE: usize = 0x04;
/// The light copy of the course model (`GTM1`; not drawn).
pub const SLOT_LIGHT: usize = 0x14;
/// The sky model (`GTM1`).
pub const SLOT_SKY: usize = 0x54;
/// The far scenery model (`GTM1`).
pub const SLOT_FAR: usize = 0x58;
/// The road surface (`GTRW`).
pub const SLOT_ROAD: usize = 0x70;
/// The AI lines (no tag).
pub const SLOT_AI: usize = 0x7C;

/// One section of the file: its slot (byte offset in the table), where it starts, its length up to the next
/// section, and its tag (the first 4 bytes, other bytes as `.`).
#[derive(Clone, Debug)]
pub struct Section {
    pub slot: usize,
    pub at: usize,
    pub len: usize,
    pub tag: String,
}

/// One drivable piece of the road surface.
#[derive(Clone, Debug, Default)]
pub struct RoadPiece {
    pub verts: Vec<[f32; 3]>,
    /// Per vertex the two shade words: A (+0x0C, the sun reaching it) and B (+0x0E, the open sky), 0xFFFF = 1 (on the
    /// point-light courses, [`Road::point_lights`], A holds lamp numbers).
    pub shade: Vec<[u16; 2]>,
    /// (a, b, c), surface, flags.
    pub tris: Vec<([u16; 3], u16, u16)>,
}

/// The road (`GTRW`).
#[derive(Clone, Debug, Default)]
pub struct Road {
    pub pieces: Vec<RoadPiece>,
    /// +0x21 = 1: the cars are lit by the street lamps (the night courses), and the road vertices' A word names the
    /// nearest lamp instead of the sun's reach.
    pub point_lights: bool,
    /// The marks (+0x24): (kind, side, distance along the lap in meters).
    pub marks: Vec<(u16, u16, f32)>,
    /// The start places (+0x2C): x, y, z, heading.
    pub starts: Vec<[f32; 4]>,
    /// The cross lines (+0x44): segment a (x, z), b (x, z), distance, direction (x, z), one more word.
    pub segments: Vec<[f32; 8]>,
    /// The wall points (+0x3C): x, y, z and a tag word ([`Road::wall_loops`]).
    pub points: Vec<([f32; 3], u32)>,
}

/// One stored wall loop: its points in order (closed from the last back to the first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WallLoop {
    pub points: Vec<[f32; 3]>,
}

impl Road {
    /// The wall points as closed loops: a loop's first point's tag holds its point count in the low 16 bits and its
    /// last point's tag the negated count. Err on a tag that does not chain.
    pub fn wall_loops(&self) -> Result<Vec<WallLoop>, Error> {
        let mut out = Vec::new();
        let mut i = 0;
        let n = self.points.len();
        while i < n {
            let count = (self.points[i].1 & 0xFFFF) as usize;
            if count < 2 || i + count > n {
                return Err(Error(format!("GTRW wall point {i}: count {count} past the {n} points")));
            }
            let last = self.points[i + count - 1].1 & 0xFFFF;
            if i32::from(last as u16 as i16) != -(count as i32) {
                return Err(Error(format!(
                    "GTRW wall point {}: tag {last:#06x}, not -{count}",
                    i + count - 1
                )));
            }
            out.push(WallLoop {
                points: self.points[i..i + count].iter().map(|p| p.0).collect(),
            });
            i += count;
        }
        Ok(out)
    }
}

/// One AI line node (0x28 bytes): type, x, z (4096 = 1 m, x mirrored: course x = -x), radius, heading word.
#[derive(Clone, Copy, Debug)]
pub struct AiNode3 {
    pub ty: i32,
    pub x: i32,
    pub z: i32,
    pub radius: i32,
    pub angle: i32,
}

/// A course file.
pub struct CourseFile {
    pub data: Vec<u8>,
    pub sections: Vec<Section>,
}

impl CourseFile {
    /// Reads the slot table.
    pub fn new(data: Vec<u8>) -> Result<CourseFile, Error> {
        if data.len() < 0xC0 {
            return Err(Error("course file too short".into()));
        }
        let r = Rd(&data);
        let offs: Vec<usize> = (0..SLOTS).map(|i| r.us(4 * i)).collect::<Result<_, _>>()?;
        let mut ends: Vec<usize> = offs.iter().copied().filter(|&o| o != 0 && o < data.len()).collect();
        ends.push(data.len());
        ends.sort_unstable();
        let mut sections = Vec::new();
        for (slot, &o) in offs.iter().enumerate() {
            if o == 0 || o >= data.len() {
                continue;
            }
            let e = ends.iter().copied().find(|&x| x > o).unwrap_or(data.len());
            let tag: String = data
                .get(o..o + 4)
                .ok_or_else(|| Error(format!("slot {:#x}: tag past the end", slot * 4)))?
                .iter()
                .map(|&b| if b.is_ascii_alphanumeric() { b as char } else { '.' })
                .collect();
            sections.push(Section {
                slot,
                at: o,
                len: e - o,
                tag,
            });
        }
        Ok(CourseFile { data, sections })
    }

    /// The section of slot `slot_byte`.
    pub fn section(&self, slot_byte: usize) -> Option<&Section> {
        self.sections.iter().find(|s| s.slot * 4 == slot_byte)
    }

    /// GTRW's own lap length (header +0x18, meters).
    pub fn road_length_m(&self) -> Option<f32> {
        let s = self.section(SLOT_ROAD).filter(|s| s.tag == "GTRW")?;
        Rd(&self.data).u32(s.at + 0x18).ok().map(f32::from_bits)
    }

    /// The road (None: no `GTRW` section).
    pub fn road(&self) -> Result<Option<Road>, Error> {
        let Some(s) = self.section(SLOT_ROAD) else {
            return Ok(None);
        };
        if s.tag != "GTRW" {
            return Ok(None);
        }
        let d = Rd(&self.data);
        let f = |o: usize| d.u32(o).map(f32::from_bits);
        let r = s.at;
        let mut road = Road {
            point_lights: d.u8(r + 0x21)? == 1,
            ..Road::default()
        };
        let nmark = usize::from(d.u16(r + 0x22)?);
        let omark = d.us(r + 0x24)?;
        for i in 0..nmark {
            let o = r + omark + 8 * i;
            road.marks.push((d.u16(o)?, d.u16(o + 2)?, f(o + 4)?));
        }
        let (nst, ost) = (d.us(r + 0x28)?, d.us(r + 0x2C)?);
        for i in 0..nst {
            let o = r + ost + 16 * i;
            road.starts.push([f(o)?, f(o + 4)?, f(o + 8)?, f(o + 12)?]);
        }
        let (np, op) = (d.us(r + 0x30)?, d.us(r + 0x34)?);
        for i in 0..np {
            let h = r + op + 0x40 * i;
            let (nv, nt) = (usize::from(d.u16(h)?), usize::from(d.u16(h + 2)?));
            let (vo, to) = (d.us(h + 4)?, d.us(h + 8)?);
            if r + vo + 16 * nv > s.at + s.len || r + to + 16 * nt > s.at + s.len {
                return Err(Error(format!("GTRW piece {i}: tables past the section")));
            }
            let verts = (0..nv)
                .map(|k| {
                    let o = r + vo + 16 * k;
                    Ok([f(o)?, f(o + 4)?, f(o + 8)?])
                })
                .collect::<Result<_, Error>>()?;
            let shade = (0..nv)
                .map(|k| {
                    let o = r + vo + 16 * k;
                    Ok([d.u16(o + 0x0C)?, d.u16(o + 0x0E)?])
                })
                .collect::<Result<_, Error>>()?;
            let tris = (0..nt)
                .map(|k| {
                    let o = r + to + 16 * k;
                    Ok(([d.u16(o)?, d.u16(o + 2)?, d.u16(o + 4)?], d.u16(o + 8)?, d.u16(o + 12)?))
                })
                .collect::<Result<_, Error>>()?;
            road.pieces.push(RoadPiece { verts, shade, tris });
        }
        let (npt, opt) = (d.us(r + 0x38)?, d.us(r + 0x3C)?);
        for i in 0..npt {
            let o = r + opt + 16 * i;
            road.points.push(([f(o)?, f(o + 4)?, f(o + 8)?], d.u32(o + 12)?));
        }
        let (ns, os) = (d.us(r + 0x40)?, d.us(r + 0x44)?);
        for i in 0..ns {
            let o = r + os + 32 * i;
            let mut a = [0f32; 8];
            for (j, x) in a.iter_mut().enumerate() {
                *x = f(o + 4 * j)?;
            }
            road.segments.push(a);
        }
        Ok(Some(road))
    }

    /// The AI lines (slot 0x7C): u32 size, u32 8, u32 offsets[8] (0 = none) by the game's line number; each line
    /// s32 n, then n nodes of 0x28 bytes. A line whose table runs past the section is left out.
    pub fn ai_lines(&self) -> Vec<(usize, Vec<AiNode3>)> {
        let Some(s) = self.section(SLOT_AI) else {
            return Vec::new();
        };
        let d = Rd(&self.data);
        let t = s.at;
        if d.u32(t + 4).ok() != Some(8) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for k in 0..8 {
            let Ok(o) = d.us(t + 8 + 4 * k) else { continue };
            if o == 0 || o + 4 > s.len {
                continue;
            }
            let Ok(n) = d.us(t + o) else { continue };
            if n == 0 || o + 4 + 0x28 * n > s.len {
                continue;
            }
            let nodes: Result<Vec<AiNode3>, Error> = (0..n)
                .map(|j| {
                    let b = t + o + 4 + 0x28 * j;
                    let i = |x: usize| d.u32(b + x).map(|v| v as i32);
                    Ok(AiNode3 {
                        ty: i(0)?,
                        x: i(4)?,
                        z: i(8)?,
                        radius: i(0x18)?,
                        angle: i(0x24)?,
                    })
                })
                .collect();
            if let Ok(nodes) = nodes {
                out.push((k, nodes));
            }
        }
        out
    }
}
