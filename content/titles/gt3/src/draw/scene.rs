//! What a `GTM1` model draws: its node programs walked over every branch (LOD levels, switch cases) with the GS
//! state their render-state ops set, and its packets as triangles (positions, normals or vertex colors, UVs).

use super::files::{Data, Model, Op, Packet, Unpack};

/// The GS drawing state a node program sets before a draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GsState {
    /// The ALPHA register (op 0x20; 0x44 blend by the source alpha, 0x48 add, 0x58 add by the frame alpha).
    pub alpha: u8,
    /// FRAME.FBMSK (op 0x24): 0x00FFFFFF alpha only, 0xFFFFFFFF depth only.
    pub fbmsk: u32,
    /// ZBUF.ZMSK (op 0x25 on: no depth writes, 0x26 off).
    pub zmsk: bool,
    /// TEST.ATE (op 0x1A on, 0x1B off).
    pub ate: bool,
    /// TEST.ATST, AREF (op 0x1C).
    pub atst: u8,
    pub aref: u8,
    /// TEST.DATE (op 0x1D on, 0x1E off).
    pub date: bool,
    /// Back faces culled (op 0x2D on, 0x2E off; on at a model's start). The front is the packets' own winding,
    /// counter-clockwise.
    pub cull: bool,
    /// The reflection rows C0 and C1 (op 0x32 / 0x33).
    pub c0: [f32; 4],
    pub c1: [f32; 4],
}

impl GsState {
    /// The entry state of a node program stream.
    pub const ENTRY: GsState = GsState {
        alpha: 0x44,
        fbmsk: 0,
        zmsk: false,
        ate: true,
        atst: 6,
        aref: 0x20,
        date: false,
        cull: true,
        c0: [1.0, 1.0, 1.0, 1.0],
        c1: [0.8, 0.8, 0.8, 0.0],
    };

    fn apply(&mut self, op: u8, a: &[u8]) {
        let f = |o: usize| {
            a.get(o..o + 4)
                .map_or(0.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let b = |o: usize| a.get(o).copied().unwrap_or(0);
        match op {
            0x1A => self.ate = true,
            0x1B => self.ate = false,
            0x1C => (self.atst, self.aref) = (b(0), b(1)),
            0x1D => self.date = true,
            0x1E => self.date = false,
            0x20 => self.alpha = b(0),
            0x24 => self.fbmsk = u32::from_le_bytes([b(0), b(1), b(2), b(3)]),
            0x25 => self.zmsk = true,
            0x26 => self.zmsk = false,
            0x2D => self.cull = true,
            0x2E => self.cull = false,
            0x32 => self.c1 = [f(0), f(0), f(0), 0.0],
            0x33 => self.c1 = [f(0), f(4), f(8), f(12)],
            0x36 => self.c0 = [f(0), f(0), f(0), 1.0],
            0x37 => self.c0 = [f(0), f(4), f(8), f(12)],
            _ => {}
        }
    }
}

/// One mesh draw found in a node program.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub node: usize,
    pub mesh: usize,
    /// The texture set slot selected (op 0x2B).
    pub set: Option<u8>,
    /// The LOD level (op 0x07 case), None outside a LOD switch.
    pub lod: Option<u8>,
    /// The switch cases (op 0x06: variable, case) the draw sits under; `u8::MAX` the default path.
    pub cases: Vec<(u16, u8)>,
    /// A fixed transform (op 0x10, column-major 4 x 4).
    pub matrix: Option<[f32; 16]>,
    pub gs: GsState,
}

fn u16a(a: &[u8], o: usize) -> usize {
    a.get(o..o + 2)
        .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

#[derive(Clone)]
struct Ctx {
    set: Option<u8>,
    lod: Option<u8>,
    cases: Vec<(u16, u8)>,
    matrix: Option<[f32; 16]>,
    gs: GsState,
}

struct Walk<'a> {
    ops: &'a [Op],
    pos: Vec<usize>,
    node: usize,
    out: Vec<Draw>,
}

impl Walk<'_> {
    fn at(&self, b: usize) -> Option<usize> {
        self.pos.binary_search(&b).ok()
    }

    fn run(&mut self, start: usize, mut c: Ctx, depth: usize) {
        let mut i = start;
        let mut steps = 0;
        while let Some(op) = self.ops.get(i)
            && depth < 32
            && steps < 100_000
        {
            steps += 1;
            let a = op.args.as_slice();
            let here = self.pos.get(i).copied().unwrap_or(0);
            let next = here + 1 + a.len();
            let mut goto = next;
            match op.op {
                0x00 => return,
                0x2B => c.set = a.first().copied(),
                0x04 | 0x05 => {
                    let mesh = if op.op == 0x04 {
                        a.first().map_or(0, |&x| usize::from(x))
                    } else {
                        u16a(a, 0)
                    };
                    self.out.push(Draw {
                        node: self.node,
                        mesh,
                        set: c.set,
                        lod: c.lod,
                        cases: c.cases.clone(),
                        matrix: c.matrix,
                        gs: c.gs,
                    });
                }
                0x35 => self.out.push(Draw {
                    node: self.node,
                    mesh: u16a(a, 0),
                    set: c.set,
                    lod: c.lod,
                    cases: c.cases.clone(),
                    matrix: c.matrix,
                    gs: c.gs,
                }),
                0x10 => {
                    let mut m = [0f32; 16];
                    for (k, v) in m.iter_mut().enumerate() {
                        *v = a
                            .get(4 * k..4 * k + 4)
                            .map_or(0.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                    }
                    c.matrix = Some(m);
                }
                0x0D => c.matrix = None,
                0x17..=0x37 => c.gs.apply(op.op, a),
                // the relative jump counts from its operand, as the switches' offsets do
                0x09 => {
                    let d = a.get(0..2).map_or(0, |b| i16::from_le_bytes([b[0], b[1]]));
                    match (here + 1).checked_add_signed(isize::from(d)) {
                        Some(t) => goto = t,
                        None => return,
                    }
                }
                0x07 => {
                    let n = usize::from(a.get(16).copied().unwrap_or(0));
                    for k in 0..n {
                        let e = here + 1 + 17 + 2 * k;
                        if let Some(t) = self.at(e + u16a(a, 17 + 2 * k)) {
                            let mut cc = c.clone();
                            cc.lod = Some(k as u8);
                            self.run(t, cc, depth + 1);
                        }
                    }
                    return;
                }
                0x06 => {
                    let var = u16a(a, 0) as u16;
                    let n = usize::from(a.get(2).copied().unwrap_or(0));
                    for k in 0..n {
                        let e = here + 1 + 3 + 2 * k;
                        if let Some(t) = self.at(e + u16a(a, 3 + 2 * k)) {
                            let mut cc = c.clone();
                            cc.cases.push((var, k as u8));
                            self.run(t, cc, depth + 1);
                        }
                    }
                    c.cases.push((var, u8::MAX));
                }
                _ => {}
            }
            match self.at(goto) {
                Some(j) => i = j,
                None => return,
            }
        }
    }
}

/// Walks node `node`'s program over every branch from the entry state.
pub fn draws(m: &Model, node: usize) -> Vec<Draw> {
    let Some(Some(ops)) = m.programs.get(node) else {
        return Vec::new();
    };
    let mut pos = Vec::with_capacity(ops.len());
    let mut o = 0usize;
    for op in ops {
        pos.push(o);
        o += 1 + op.args.len();
    }
    let mut w = Walk {
        ops,
        pos,
        node,
        out: Vec::new(),
    };
    let c = Ctx {
        set: None,
        lod: None,
        cases: Vec::new(),
        matrix: None,
        gs: GsState::ENTRY,
    };
    w.run(0, c, 0);
    w.out
}

/// Every draw of the model, node by node.
pub fn all_draws(m: &Model) -> Vec<Draw> {
    (0..m.programs.len()).flat_map(|n| draws(m, n)).collect()
}

/// One vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub p: [f32; 3],
    pub n: Option<[f32; 3]>,
    /// Vertex color, GS scale (0x80 = 1.0).
    pub c: Option<[u8; 4]>,
    pub uv: [f32; 2],
    /// The UV slot read as three floats: the normal of a reflection packet.
    pub un: Option<[f32; 3]>,
}

/// A packet's triangles.
pub struct Tris {
    pub verts: Vec<Vertex>,
    pub tris: Vec<[u32; 3]>,
}

fn f3(v: &[u32], i: usize) -> [f32; 3] {
    std::array::from_fn(|k| f32::from_bits(v.get(3 * i + k).copied().unwrap_or(0)))
}

fn f2(v: &[u32], i: usize) -> [f32; 2] {
    std::array::from_fn(|k| f32::from_bits(v.get(2 * i + k).copied().unwrap_or(0)))
}

fn by_addr<T: Clone>(v: &[(u16, Vec<T>)], a: u16) -> Option<&Vec<T>> {
    v.iter().find(|(x, _)| *x == a).map(|(_, v)| v)
}

/// Decodes a packet: VU address 0 (and 32) positions V3-32; 64 the strip table S-8 (count, then 3 x (length - 2)
/// per strip) or the UVs (V2-32, or V3-32); 128 (and 160) normals V3-32 or colors V4-8. Strips alternate their
/// winding.
pub fn packet_tris(p: &Packet) -> Tris {
    type L<T> = Vec<(u16, Vec<T>)>;
    let mut pos: L<[f32; 3]> = Vec::new();
    let mut uv3: L<[f32; 3]> = Vec::new();
    let mut nrm: L<[f32; 3]> = Vec::new();
    let mut uvs: L<[f32; 2]> = Vec::new();
    let mut col: L<[u8; 4]> = Vec::new();
    let mut strips: Vec<usize> = Vec::new();
    for u in &p.unpacks {
        let a = u.addr();
        let n = u.count();
        let (comp, bits) = Unpack::format(u.cmd);
        match (&u.data, comp, bits, a) {
            (Data::W32(v), 3, 32, 0 | 32) => pos.push((a, (0..n).map(|i| f3(v, i)).collect())),
            (Data::W32(v), 3, 32, 128 | 160) => nrm.push((a - 128, (0..n).map(|i| f3(v, i)).collect())),
            (Data::W8(v), 1, 8, 64) => {
                let k = usize::from(v.first().copied().unwrap_or(0));
                let hi = k.min(v.len().saturating_sub(1));
                strips = v
                    .get(1..=hi)
                    .unwrap_or(&[])
                    .iter()
                    .map(|&x| usize::from(x) / 3 + 2)
                    .collect();
            }
            (Data::W32(v), 2, 32, 64 | 96) => uvs.push((a - 64, (0..n).map(|i| f2(v, i)).collect())),
            (Data::W32(v), 3, 32, 64 | 96) => {
                uvs.push((a - 64, (0..n).map(|i| [f3(v, i)[0], f3(v, i)[1]]).collect()));
                uv3.push((a - 64, (0..n).map(|i| f3(v, i)).collect()));
            }
            (Data::W8(v), 4, 8, 128 | 160) => col.push((
                a - 128,
                (0..n)
                    .map(|i| std::array::from_fn(|k| v.get(4 * i + k).copied().unwrap_or(0)))
                    .collect(),
            )),
            _ => {}
        }
    }
    let mut verts = Vec::new();
    for (a, ps) in &pos {
        let (un, nn, cn, u3) = (
            by_addr(&uvs, *a),
            by_addr(&nrm, *a),
            by_addr(&col, *a),
            by_addr(&uv3, *a),
        );
        for (i, &p) in ps.iter().enumerate() {
            verts.push(Vertex {
                p,
                n: nn.and_then(|v| v.get(i).copied()),
                c: cn.and_then(|v| v.get(i).copied()),
                uv: un.and_then(|v| v.get(i).copied()).unwrap_or([0.0, 0.0]),
                un: u3.and_then(|v| v.get(i).copied()),
            });
        }
    }
    let mut tris = Vec::new();
    let mut v = 0usize;
    for &n in &strips {
        for j in 0..n.saturating_sub(2) {
            let (a, b, c) = (v + j, v + j + 1, v + j + 2);
            if c >= verts.len() {
                break;
            }
            tris.push(if j % 2 == 0 {
                [a as u32, b as u32, c as u32]
            } else {
                [b as u32, a as u32, c as u32]
            });
        }
        v += n;
    }
    Tris { verts, tris }
}

/// The packet's GIF tag PRIM register (VU address 192, PRE set): bit 6 ABE.
pub fn packet_prim(p: &Packet) -> Option<u16> {
    p.unpacks.iter().find(|u| u.addr() == 192).and_then(|u| match &u.data {
        Data::W32(v) if v.len() >= 2 && v[1] & (1 << 14) != 0 => Some(((v[1] >> 15) & 0x7FF) as u16),
        _ => None,
    })
}

#[cfg(test)]
mod tests;
