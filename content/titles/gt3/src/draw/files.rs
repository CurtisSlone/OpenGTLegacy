//! GT3's car files as the drawing reads them: a 64-byte slot table and the
//! sections `GTCI` (fitting points: the lamps), `GTM1` (the body model), `GTTR` (the tire texture) and `GTTW` (the
//! wheel model). A `GTM1` holds materials, node programs, meshes of VIF packets and `Tex1` texture sets (GS register
//! words, PSMCT32 uploads and per paint the CLUT words). Read only: every offset is bounds-checked, a file that does
//! not follow the layout is an error.

use ovol::format::Error;

use super::gs::Gs;

/// Bounds-checked little-endian reads of one file.
pub struct Rd<'a>(pub &'a [u8]);

impl Rd<'_> {
    fn bad(&self, o: usize, n: usize) -> Error {
        Error(format!("read of {n} bytes past the end at {o:#x}"))
    }
    pub fn bytes(&self, o: usize, n: usize) -> Result<&[u8], Error> {
        o.checked_add(n)
            .and_then(|e| self.0.get(o..e))
            .ok_or_else(|| self.bad(o, n))
    }
    fn arr<const N: usize>(&self, o: usize) -> Result<[u8; N], Error> {
        self.bytes(o, N).and_then(|b| b.try_into().map_err(|_| self.bad(o, N)))
    }
    pub fn u8(&self, o: usize) -> Result<u8, Error> {
        self.0.get(o).copied().ok_or_else(|| self.bad(o, 1))
    }
    pub fn u16(&self, o: usize) -> Result<u16, Error> {
        self.arr(o).map(u16::from_le_bytes)
    }
    pub fn u32(&self, o: usize) -> Result<u32, Error> {
        self.arr(o).map(u32::from_le_bytes)
    }
    pub fn u64(&self, o: usize) -> Result<u64, Error> {
        self.arr(o).map(u64::from_le_bytes)
    }
    pub fn us(&self, o: usize) -> Result<usize, Error> {
        self.u32(o).map(|v| v as usize)
    }
    pub fn words(&self, o: usize, n: usize) -> Result<Vec<u32>, Error> {
        (0..n).map(|i| self.u32(o + 4 * i)).collect()
    }
}

/// One texture entry of a `Tex1` set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Entry {
    /// The GS TEX0 register.
    pub tex0: u64,
    /// The GS CLAMP register (+0x20): WMS bits 0..1, WMT bits 2..3.
    pub clamp: u64,
}

/// One PSMCT32 image transfer into GS memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Upload {
    pub dbp: u16,
    pub dbw: u16,
    pub w: u16,
    pub h: u16,
}

/// A `Tex1` texture set.
#[derive(Clone, Debug, PartialEq)]
pub struct Tex1 {
    pub entries: Vec<Entry>,
    pub uploads: Vec<Upload>,
    /// The transfer data, all uploads in order.
    pub data: Vec<u8>,
    /// The color table: per body color, its CLUT words ([`color_word`]).
    pub colors: Option<Vec<Vec<u32>>>,
}

impl Tex1 {
    /// Reads the set at `at`.
    pub fn parse(r: &Rd, at: usize) -> Result<Tex1, Error> {
        if r.bytes(at, 4)? != b"Tex1" {
            return Err(Error(format!("no Tex1 at {at:#x}")));
        }
        let n = usize::from(r.u16(at + 0x14)?);
        let nu = usize::from(r.u16(at + 0x16)?);
        let eo = r.us(at + 0x18)?;
        let uo = r.us(at + 0x1C)?;
        let co = r.us(at + 0x20)?;
        let entries = (0..n)
            .map(|i| {
                Ok(Entry {
                    tex0: r.u64(at + eo + 0x28 * i)?,
                    clamp: r.u64(at + eo + 0x28 * i + 0x20)?,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let mut uploads = Vec::with_capacity(nu);
        let mut data = Vec::new();
        if nu > 0 {
            let ds = r.us(at + uo)?;
            let mut len = 0usize;
            for j in 0..nu {
                let o = at + uo + 4 + 12 * j;
                let u = Upload {
                    dbp: r.u16(o)?,
                    dbw: r.u16(o + 2)?,
                    w: r.u16(o + 4)?,
                    h: r.u16(o + 6)?,
                };
                len += usize::from(u.w) * usize::from(u.h) * 4;
                uploads.push(u);
            }
            data = r.bytes(at + ds, len)?.to_vec();
        }
        let colors = if co != 0 {
            let nc = r.us(at + co)?;
            let mut cs = Vec::new();
            for i in 0..nc {
                let o = r.us(at + co + 4 + 4 * i)?;
                let k = r.us(at + o)?;
                cs.push(r.words(at + o + 4, k)?);
            }
            Some(cs)
        } else {
            None
        };
        Ok(Tex1 {
            entries,
            uploads,
            data,
            colors,
        })
    }

    /// The set's GS memory after its uploads.
    pub fn gs(&self) -> Gs {
        let mut gs = Gs::default();
        let mut o = 0;
        for u in &self.uploads {
            let n = usize::from(u.w) * usize::from(u.h) * 4;
            let d = self.data.get(o..o + n).unwrap_or(&[]);
            gs.write32(u32::from(u.dbp), u32::from(u.dbw), u32::from(u.w), u32::from(u.h), d);
            o += n;
        }
        gs
    }
}

/// A texture's fields from its TEX0 word.
#[derive(Clone, Copy, Debug)]
pub struct Tex0 {
    pub tbp: u32,
    pub tbw: u32,
    pub psm: u32,
    pub tw: u32,
    pub th: u32,
    pub tcc: u32,
    pub cbp: u32,
    pub cpsm: u32,
    pub csa: u32,
}

impl Tex0 {
    pub fn of(v: u64) -> Tex0 {
        let f = |s: u32, w: u32| ((v >> s) & ((1u64 << w) - 1)) as u32;
        Tex0 {
            tbp: f(0, 14),
            tbw: f(14, 6),
            psm: f(20, 6),
            tw: 1u32.checked_shl(f(26, 4)).unwrap_or(0),
            th: 1u32.checked_shl(f(30, 4)).unwrap_or(0),
            tcc: f(34, 1),
            cbp: f(37, 14),
            cpsm: f(51, 4),
            csa: f(56, 5),
        }
    }
}

/// A color word: bits 23-31 the texture (0-based in the set), bits 5-18 its CLUT's GS block, bits 0-4 the CLUT's
/// 16-color slot. The texture and its TEX0 for that color.
pub fn color_word(entries: &[Entry], word: u32) -> Option<(usize, u64)> {
    let i = (word >> 23) as usize;
    let e = entries.get(i)?;
    let cbp = u64::from((word >> 5) & 0x3FFF);
    let csa = u64::from(word & 0x1F);
    Some((
        i,
        (e.tex0 & !(0x3FFFu64 << 37) & !(0x1Fu64 << 56)) | cbp << 37 | csa << 56,
    ))
}

/// Every texture's TEX0 for body color `c` (the default entries where the color record does not list them).
pub fn colored(set: &Tex1, c: usize) -> Vec<u64> {
    let mut v: Vec<u64> = set.entries.iter().map(|e| e.tex0).collect();
    if let Some(r) = set.colors.as_ref().and_then(|cs| cs.get(c)) {
        for &w in r {
            if let Some((i, t)) = color_word(&set.entries, w)
                && let Some(x) = v.get_mut(i)
            {
                *x = t;
            }
        }
    }
    v
}

/// One decoded picture: RGBA (GS alpha 0x80 = 1.0 scaled to 255).
#[derive(Clone, Debug)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// Texels with alpha below half, and partly clear ones.
    pub clear: usize,
    pub partial: usize,
}

/// Reads texture `tex0` out of GS memory as an RGBA picture.
pub fn picture(gs: &Gs, tex0: u64) -> Picture {
    let t = Tex0::of(tex0);
    let pal: Vec<[u8; 4]> = match t.psm {
        20 | 0x24 | 0x2C => (0..16).map(|c| gs.clut(t.cbp, t.cpsm, t.csa * 16 + c)).collect(),
        19 | 0x1B => (0..256).map(|c| gs.clut(t.cbp, t.cpsm, c)).collect(),
        _ => Vec::new(),
    };
    let p = |i: u8| pal.get(usize::from(i)).copied().unwrap_or([255, 0, 255, 0x80]);
    let (tw, th) = (t.tw.min(2048), t.th.min(2048));
    let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
    let (mut clear, mut partial) = (0, 0);
    for y in 0..th {
        for x in 0..tw {
            let c = match t.psm {
                20 => p(gs.r4(t.tbp, t.tbw, x, y)),
                19 => p(gs.r8(t.tbp, t.tbw, x, y)),
                0x1B => p(gs.r32(t.tbp, t.tbw, x, y)[3]),
                0x24 => p(gs.r32(t.tbp, t.tbw, x, y)[3] & 0xF),
                0x2C => p(gs.r32(t.tbp, t.tbw, x, y)[3] >> 4),
                0 => gs.r32(t.tbp, t.tbw, x, y),
                1 => {
                    let mut c = gs.r32(t.tbp, t.tbw, x, y);
                    c[3] = 0x80;
                    c
                }
                2 => gs.r16(t.tbp, t.tbw, x, y),
                _ => [255, 0, 255, 0x80],
            };
            let a = (u32::from(c[3]) * 2).min(255) as u8;
            if a < 0x80 {
                clear += 1;
            } else if a < 0xF8 {
                partial += 1;
            }
            rgba.extend_from_slice(&[c[0], c[1], c[2], if t.tcc == 0 { 255 } else { a }]);
        }
    }
    Picture {
        w: tw,
        h: th,
        rgba,
        clear,
        partial,
    }
}

/// Operand bytes after a node program op, for the fixed-length ops (0x06, 0x07, 0x0A are variable).
fn op_len(op: u8) -> Option<usize> {
    Some(match op {
        0x00 | 0x0B | 0x0C | 0x0D | 0x1A | 0x1B | 0x1D | 0x1E | 0x22 | 0x23 | 0x25 | 0x26 | 0x2D | 0x2E => 0,
        0x04 | 0x1F | 0x29 | 0x2B | 0x2F => 1,
        0x05 | 0x09 | 0x1C | 0x20 => 2,
        0x21 | 0x24 | 0x32 | 0x35 => 4,
        0x33 => 16,
        0x10 => 64,
        _ => return None,
    })
}

/// One node program instruction: the op byte and its operand bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Op {
    pub op: u8,
    pub args: Vec<u8>,
}

fn decode_op(r: &Rd, o: usize) -> Result<(Op, usize), Error> {
    let op = r.u8(o)?;
    let n = match op {
        // culling box: u8 corners, corners x 3 floats, u16 bytes to skip when out of view
        0x0A => 1 + 12 * usize::from(r.u8(o + 1)?) + 2,
        // switch: u16 variable, u8 cases, cases x u16
        0x06 => 3 + 2 * usize::from(r.u8(o + 3)?),
        // LOD switch: 4 floats, u8 levels, levels x u16
        0x07 => 17 + 2 * usize::from(r.u8(o + 17)?),
        _ => op_len(op).ok_or_else(|| Error(format!("unknown node op {op:#04x} at {o:#x}")))?,
    };
    Ok((
        Op {
            op,
            args: r.bytes(o + 1, n)?.to_vec(),
        },
        1 + n,
    ))
}

/// One VIF UNPACK of a packet.
#[derive(Clone, Debug, PartialEq)]
pub struct Unpack {
    /// The immediate (VU address in bits 0-9).
    pub imm: u16,
    /// The command byte (bits 0-3 the format).
    pub cmd: u8,
    /// The element count (0 = 256).
    pub num: u8,
    pub data: Data,
}

/// An UNPACK's payload.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    W32(Vec<u32>),
    W16(Vec<u16>),
    W8(Vec<u8>),
}

impl Unpack {
    pub fn count(&self) -> usize {
        if self.num == 0 { 256 } else { usize::from(self.num) }
    }
    pub fn addr(&self) -> u16 {
        self.imm & 0x3FF
    }
    /// Components per element and bits per component.
    pub fn format(cmd: u8) -> (usize, usize) {
        let vt = cmd & 0xF;
        (usize::from(vt >> 2) + 1, [32, 16, 8, 5][usize::from(vt & 3)])
    }
}

/// One packet: a VIF stream of UNPACKs.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    /// Bits 0-8 the texture (1-based in the selected set; 0 none, 0x1FF the runtime slot), bits 9-15 the GTM1
    /// material (1-based).
    pub tex: u16,
    pub unpacks: Vec<Unpack>,
}

/// One mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// Header flags: low byte the chunk kind (0 unlit, 1 lit, 2 reflection pass, 4 glint, 5 light shadow).
    pub flags: u16,
    pub packets: Vec<Packet>,
}

/// A `GTM1` model.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// Materials (20 words each): 12..14 the emission, 17 flags (bit 0 a brake lamp material).
    pub materials: Vec<[u32; 20]>,
    /// The paints' material palettes (header +0x1A entries).
    pub palettes: usize,
    /// The material sets, one per paint (header +0x38: `palettes` offsets, each to `materials.len()` records;
    /// gt3-decomp `modelset_select_material_set`, which `CarModel::draw` calls with the paint). Empty when the
    /// header names none.
    pub material_sets: Vec<Vec<[u32; 20]>>,
    pub programs: Vec<Option<Vec<Op>>>,
    pub meshes: Vec<Mesh>,
    /// Texture tables: per table, per set slot, the set index.
    pub tables: Vec<Vec<Option<usize>>>,
    pub sets: Vec<Tex1>,
}

fn parse_packet(r: &Rd, s: usize, e: usize, tex: u16) -> Result<Packet, Error> {
    let mut o = s;
    let mut unpacks = Vec::new();
    while o + 4 <= e {
        let imm = r.u16(o)?;
        let num = r.u8(o + 2)?;
        let cmd = r.u8(o + 3)?;
        if cmd == 0 && imm == 0 && num == 0 {
            break;
        }
        if cmd & 0x60 != 0x60 {
            return Err(Error(format!("packet at {s:#x}: VIF command {cmd:#04x} at {o:#x}")));
        }
        o += 4;
        let n = if num == 0 { 256 } else { usize::from(num) };
        let (c, b) = Unpack::format(cmd);
        let len = (c * b * n).div_ceil(32) * 4;
        let raw = r.bytes(o, len)?;
        let used = (c * b * n).div_ceil(8);
        let data = match b {
            32 => Data::W32(
                raw.chunks_exact(4)
                    .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
                    .collect(),
            ),
            16 => Data::W16(
                raw.get(..used)
                    .unwrap_or(&[])
                    .chunks_exact(2)
                    .map(|x| u16::from_le_bytes([x[0], x[1]]))
                    .collect(),
            ),
            8 => Data::W8(raw.get(..used).unwrap_or(&[]).to_vec()),
            _ => return Err(Error(format!("packet at {s:#x}: 5-bit unpack"))),
        };
        unpacks.push(Unpack { imm, cmd, num, data });
        o += len;
    }
    Ok(Packet { tex, unpacks })
}

fn arr20(v: Vec<u32>) -> [u32; 20] {
    let mut a = [0; 20];
    for (x, y) in a.iter_mut().zip(v) {
        *x = y;
    }
    a
}

impl Model {
    /// Reads the model at `g` (offsets count from its tag).
    pub fn parse(r: &Rd, g: usize) -> Result<Model, Error> {
        if r.bytes(g, 4)? != b"GTM1" {
            return Err(Error(format!("no GTM1 at {g:#x}")));
        }
        let nn = usize::from(r.u16(g + 0x10)?);
        let nm = usize::from(r.u16(g + 0x12)?);
        let nmat = usize::from(r.u16(g + 0x14)?);
        let nsets = usize::from(r.u16(g + 0x16)?);
        let ntab = usize::from(r.u16(g + 0x18)?);
        let npal = usize::from(r.u16(g + 0x1A)?);
        let tnode = r.us(g + 0x20)?;
        let tmesh = r.us(g + 0x24)?;
        let tmat = r.us(g + 0x28)?;
        let tset = r.us(g + 0x2C)?;
        let t34 = r.us(g + 0x34)?;
        let materials = (0..nmat)
            .map(|k| r.words(g + tmat + 0x50 * k, 20).map(arr20))
            .collect::<Result<_, _>>()?;
        let tsets = r.us(g + 0x38)?;
        let material_sets = if npal == 0 || tsets == 0 {
            Vec::new()
        } else {
            r.words(g + tsets, npal)?
                .into_iter()
                .map(|o| {
                    (0..nmat)
                        .map(|k| r.words(g + o as usize + 0x50 * k, 20).map(arr20))
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<_, _>>()?
        };
        let mesh_off = r.words(g + tmesh, nm)?;
        let first_mesh = mesh_off.first().map_or(0, |&x| x as usize);
        let prog = r.words(g + tnode, nn)?;
        let mut programs = Vec::with_capacity(nn);
        for i in 0..nn {
            let p = prog.get(i).copied().unwrap_or(0) as usize;
            if p == 0 {
                programs.push(None);
                continue;
            }
            // a program runs to the next one (programs follow each other in node order) or to the first mesh
            let next = prog
                .get(i + 1..)
                .and_then(|v| v.iter().copied().find(|&x| x != 0))
                .map(|x| x as usize);
            let end = next.unwrap_or(first_mesh);
            let mut o = g + p;
            let mut ops = Vec::new();
            while o < g + end {
                let (op, n) = decode_op(r, o)?;
                o += n;
                ops.push(op);
            }
            if o != g + end {
                return Err(Error(format!("GTM1 at {g:#x}: node {i} program runs past {end:#x}")));
            }
            if next.is_none() {
                // the last program: the zeros after its end op are the padding to 16
                while ops.len() > 1 && ops.last().is_some_and(|x| x.op == 0) && ops[ops.len() - 2].op == 0 {
                    ops.pop();
                }
            }
            programs.push(Some(ops));
        }
        let mut meshes = Vec::with_capacity(nm);
        for (i, &m) in mesh_off.iter().enumerate() {
            let mo = g + m as usize;
            let flags = r.u16(mo + 8)?;
            let np = usize::from(r.u16(mo + 10)?);
            let mut packets = Vec::with_capacity(np);
            for k in 0..np {
                let rec = mo + 0x10 + 8 * k;
                let s = mo + r.us(rec)?;
                let qw = usize::from(r.u16(rec + 4)?);
                let tex = r.u16(rec + 6)?;
                packets.push(parse_packet(r, s, s + 16 * qw, tex).map_err(|e| Error(format!("mesh {i}: {}", e.0)))?);
            }
            meshes.push(Mesh { flags, packets });
        }
        let table_offs: Vec<usize> = if ntab > 0 {
            r.words(g + t34, ntab)?.into_iter().map(|x| x as usize).collect()
        } else if tset != 0 {
            vec![tset]
        } else {
            Vec::new()
        };
        let mut set_at: Vec<usize> = Vec::new();
        let mut sets = Vec::new();
        let mut tables = Vec::new();
        for &t in &table_offs {
            let mut row = Vec::with_capacity(nsets);
            for k in 0..nsets {
                let o = r.us(g + t + 4 * k)?;
                if o == 0 {
                    row.push(None);
                    continue;
                }
                let idx = match set_at.iter().position(|&x| x == o) {
                    Some(i) => i,
                    None => {
                        set_at.push(o);
                        sets.push(Tex1::parse(r, g + o)?);
                        set_at.len() - 1
                    }
                };
                row.push(Some(idx));
            }
            tables.push(row);
        }
        Ok(Model {
            materials,
            palettes: npal,
            material_sets,
            programs,
            meshes,
            tables,
            sets,
        })
    }
}

/// `GTCI`'s lamp tables (0 headlamps, 1 tail lamps, 2 brake lamps): each record as words (0x80 bytes: words 12..14
/// the position).
pub type Lamps = [Vec<Vec<u32>>; 3];

/// A car file (`cars/day|eve|night/<model>`).
#[derive(Clone, Debug)]
pub struct CarFile {
    pub lamps: Lamps,
    /// `GTM1`: the body.
    pub body: Model,
    /// `GTTR`: +0x10 the tire's repeat count, and its texture set.
    pub tire_head: u32,
    pub tire: Tex1,
    /// `GTTW`: the wheel model.
    pub wheel: Model,
}

fn section(r: &Rd, at: usize, tag: &[u8; 4]) -> Result<(), Error> {
    if r.bytes(at, 4)? != tag {
        return Err(Error(format!("no {} at {at:#x}", String::from_utf8_lossy(tag))));
    }
    Ok(())
}

impl CarFile {
    /// Reads a car file.
    pub fn parse(d: &[u8]) -> Result<CarFile, Error> {
        let r = Rd(d);
        let s = r.words(0, 16)?;
        if s[0] != 0 || s[1] != 0x40 {
            return Err(Error("not a GT3 car file".into()));
        }
        let ci = s[1] as usize;
        section(&r, ci, b"GTCI")?;
        let mut lamps: Lamps = Default::default();
        for (i, tab) in lamps.iter_mut().enumerate() {
            let (n, o) = (r.us(ci + 0x40 + 8 * i)?, r.us(ci + 0x44 + 8 * i)?);
            for k in 0..n {
                tab.push(r.words(ci + o + 0x80 * k, 32)?);
            }
        }
        let body = Model::parse(&r, s[2] as usize)?;
        let tr = s[3] as usize;
        section(&r, tr, b"GTTR")?;
        let tire_head = r.u32(tr + 0x10)?;
        let tire = Tex1::parse(&r, tr + 0x20)?;
        let tw = s[4] as usize;
        section(&r, tw, b"GTTW")?;
        let wheel = Model::parse(&r, tw + 0x20)?;
        Ok(CarFile {
            lamps,
            body,
            tire_head,
            tire,
            wheel,
        })
    }
}

#[cfg(test)]
mod tests;
