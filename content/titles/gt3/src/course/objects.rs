//! A course's drawn pieces: every mesh of the course, light, far and sky models cut into objects by kind (road,
//! ground, walls, buildings, trees, props, signs; the other models' kind fixed), each a list of triangles per
//! material key, and one object per road piece (`collision`, not drawn). As legacy's course export made them, with
//! each packet's GS state in its material key ([`gs_tag`]) and its vertex colors as the GS bytes ([`col_gs`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ovol::models::records::course::LitTerms;

use super::file::Road;
use super::model::{GsState, Model, Texture};

/// The kinds, in the order the drawing lists them.
pub const KINDS: [&str; 11] = [
    "road",
    "ground",
    "walls",
    "buildings",
    "trees",
    "props",
    "signs",
    "far",
    "sky",
    "lod",
    "collision",
];

/// A triangle corner: position, UV, RGBA (0..1).
pub type Corner = ([f32; 3], [f32; 2], [f32; 4]);
/// A triangle.
pub type Tri = [Corner; 3];

/// A lit packet's triangles' vertex normals (in `prims` order) and its lit terms.
pub type LitPacket = (Vec<[[f32; 3]; 3]>, LitTerms);

/// One object: its triangles by material key.
#[derive(Clone, Debug)]
pub struct Object {
    pub name: String,
    pub kind: &'static str,
    pub model: &'static str,
    pub node: Option<usize>,
    pub mesh: Option<usize>,
    pub set: Option<usize>,
    /// Material key to triangles.
    pub prims: BTreeMap<String, Vec<Tri>>,
    /// Material key to its triangles' draw order keys (as `prims`): the mesh's first place in the node programs
    /// << 32, the packet << 16, the triangle in its strips ([`draw_ranks`]).
    pub order: BTreeMap<String, Vec<u64>>,
    /// The lit packets' material keys (`<key>@L<material>`, `s` after it with the color scale bit): their triangles'
    /// vertex normals, in `prims` order, and their lit terms.
    pub lit: BTreeMap<String, LitPacket>,
    /// The texture keys it uses (`s3:t017`).
    pub textures: BTreeSet<String>,
    pub strips_verts: usize,
    pub tro_bytes: usize,
    pub uv_over: usize,
}

impl Object {
    pub fn faces(&self) -> usize {
        self.prims.values().map(Vec::len).sum()
    }
}

/// A texture's facts: its key, size, wrap, and whether it is a cut-out, blended or mostly green.
#[derive(Clone, Debug)]
pub struct TexInfo {
    pub key: String,
    pub w: u32,
    pub h: u32,
    pub wrap: [u32; 2],
    pub cut: bool,
    pub blend: bool,
    pub green: bool,
    /// The texels' highest alpha (0..255, the GS alpha doubled).
    pub top: u8,
    /// Some texel is partly clear (alpha strictly between 0 and 255).
    pub partly: bool,
}

fn tex_info(set: usize, idx: usize, t: &Texture) -> TexInfo {
    let n = (t.tex0.tw * t.tex0.th) as usize;
    let (mut g, mut opaque) = (0usize, 0usize);
    for p in t.rgba.chunks(4) {
        if p[3] >= 0x80 {
            opaque += 1;
            if u32::from(p[1]) > u32::from(p[0]) + 8 && u32::from(p[1]) > u32::from(p[2]) + 8 {
                g += 1;
            }
        }
    }
    TexInfo {
        key: format!("s{set}:t{:03}", idx + 1),
        w: t.tex0.tw,
        h: t.tex0.th,
        wrap: t.wrap,
        cut: t.clear * 20 > n,
        blend: t.partial * 10 > n,
        green: opaque > 0 && g * 3 > opaque,
        top: t.rgba.chunks(4).map(|p| p[3]).max().unwrap_or(0),
        partly: t.rgba.chunks(4).any(|p| p[3] > 0 && p[3] < 255),
    }
}

/// The 0.5 cut a textured cut-out or blended texture gets when nothing else decides (the glTF convention of the
/// legacy course export).
pub const EXPORT_CUT: f32 = 0.5;

/// GT3's own alpha rule for a packet the export would cut at [`EXPORT_CUT`]
/// (COURSE-TEX-A and TEX-SWEEP-B / C), as a material key mark (`~T..`, [`AlphaMark`]); None: the 0.5 cut stays.
///
/// * the chunk's test failing with AFAIL FB_ONLY or RGB_ONLY under ALPHA `(Cs - Cd) As + Cd`: the failing texels are
///   still drawn, blended, without depth. Where every texel of the texture fails, the whole packet is drawn that way
///   (`~Tfb`); on the sky, where some texels pass and some are partly clear, too (`~Tsky`: passing texels draw with
///   depth, failing ones blend without it, all behind the scene); else the 0.5 cut stays;
/// * else the test off or passing every texel: every texel drawn, its alpha unused (`~Toff`); a test below 0.5:
///   cut there (`~Tg<ref>` GREATER, `~Te<ref>` GEQUAL); a test of 0.5 and up keeps 0.5 (with mips a cut at 1.0 would
///   thin the far cards away).
///
/// `label`: the model (`course`, `sky`, `far`; the light model is not drawn); `gs`: the chunk's state at its first
/// draw (None: no program draws it); `blends`: PRIM.ABE; `info`: the texture's facts (None: untextured).
pub fn alpha_mark(label: &str, gs: Option<&GsState>, blends: bool, info: Option<&TexInfo>) -> Option<String> {
    let gs = gs?;
    let info = info?;
    if !matches!(label, "course" | "sky" | "far") || !(info.cut || info.blend) {
        return None;
    }
    // blended by its tag (`#Gb..`): no cut to replace
    if blends && gs.test_passes_all() {
        return None;
    }
    if matches!(gs.afail, super::model::AFAIL_FB_ONLY | super::model::AFAIL_RGB_ONLY)
        && gs.alpha == super::model::ALPHA_NORMAL
        && let Some(c) = gs.cutoff()
    {
        let passes = f32::from(info.top) / 255.0 >= c;
        let sky_blend = label == "sky" && passes && info.partly;
        return match (passes, sky_blend) {
            (_, true) => Some("~Tsky".into()),
            (false, _) => Some("~Tfb".into()),
            (true, false) => None,
        };
    }
    let cut = match gs.cutoff() {
        Some(c) => c,
        None if gs.test_passes_all() => 0.0,
        None => return None,
    };
    if cut >= EXPORT_CUT {
        return None;
    }
    Some(if cut == 0.0 {
        "~Toff".into()
    } else {
        format!("~T{}{:02X}", if gs.atst.0 == 6 { 'g' } else { 'e' }, gs.atst.1)
    })
}

/// A material key's alpha mark ([`alpha_mark`]), read back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMark {
    /// Every texel drawn, its alpha unused.
    Off,
    /// Cut at this cutoff (0..1 of the texel alpha).
    Cut(f32),
    /// Drawn blended without depth writes (`fb`: every texel fails the test; else the sky's partly clear rule).
    Blended { fb: bool },
}

/// Splits a material key's alpha mark off: (the key without it, the mark). A mark that does not read is an error.
pub fn split_alpha_mark(key: &str) -> Result<(&str, Option<AlphaMark>), String> {
    let Some(i) = key.find("~T") else {
        return Ok((key, None));
    };
    let (k, m) = (&key[..i], &key[i + 2..]);
    let mark = match m {
        "off" => AlphaMark::Off,
        "fb" => AlphaMark::Blended { fb: true },
        "sky" => AlphaMark::Blended { fb: false },
        _ => {
            let bad = || format!("material key {key:?}: alpha mark {m:?} does not read");
            let (method, r) = match m.split_at_checked(1) {
                Some(("g", r)) => (6u8, r),
                Some(("e", r)) => (5u8, r),
                _ => return Err(bad()),
            };
            let r = u8::from_str_radix(r, 16).map_err(|_| bad())?;
            let gs = GsState {
                atst: (method, r),
                ..GsState::default()
            };
            AlphaMark::Cut(gs.cutoff().ok_or_else(bad)?)
        }
    };
    Ok((k, Some(mark)))
}

/// The road surface by 8 m cells: the road triangles over each (x, z) cell.
pub struct RoadGrid {
    cells: HashMap<(i32, i32), Vec<[[f32; 3]; 3]>>,
}

const CELL: f32 = 8.0;

impl RoadGrid {
    pub fn new(road: &Road) -> RoadGrid {
        let mut cells: HashMap<(i32, i32), Vec<[[f32; 3]; 3]>> = HashMap::new();
        for p in &road.pieces {
            for (t, _, _) in &p.tris {
                let Some(v) = t
                    .iter()
                    .map(|&k| p.verts.get(usize::from(k)).copied())
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                let v = [v[0], v[1], v[2]];
                let (x0, x1) = (
                    v.iter().map(|a| a[0]).fold(f32::MAX, f32::min),
                    v.iter().map(|a| a[0]).fold(f32::MIN, f32::max),
                );
                let (z0, z1) = (
                    v.iter().map(|a| a[2]).fold(f32::MAX, f32::min),
                    v.iter().map(|a| a[2]).fold(f32::MIN, f32::max),
                );
                for cx in (x0 / CELL).floor() as i32..=(x1 / CELL).floor() as i32 {
                    for cz in (z0 / CELL).floor() as i32..=(z1 / CELL).floor() as i32 {
                        cells.entry((cx, cz)).or_default().push(v);
                    }
                }
            }
        }
        RoadGrid { cells }
    }

    /// The road's height under (x, z), if a road triangle covers it.
    fn height(&self, x: f32, z: f32) -> Option<f32> {
        let c = self
            .cells
            .get(&((x / CELL).floor() as i32, (z / CELL).floor() as i32))?;
        for v in c {
            let (ax, az, bx, bz, cx, cz) = (v[0][0], v[0][2], v[1][0], v[1][2], v[2][0], v[2][2]);
            let den = (bz - cz) * (ax - cx) + (cx - bx) * (az - cz);
            if den.abs() < 1e-6 {
                continue;
            }
            let w0 = ((bz - cz) * (x - cx) + (cx - bx) * (z - cz)) / den;
            let w1 = ((cz - az) * (x - cx) + (ax - cx) * (z - cz)) / den;
            let w2 = 1.0 - w0 - w1;
            if w0 >= -1e-3 && w1 >= -1e-3 && w2 >= -1e-3 {
                return Some(w0 * v[0][1] + w1 * v[1][1] + w2 * v[2][1]);
            }
        }
        None
    }

    /// Within `r` m of any road triangle's cell.
    fn near(&self, x: f32, z: f32, r: f32) -> bool {
        let k = (r / CELL).ceil() as i32;
        let (cx, cz) = ((x / CELL).floor() as i32, (z / CELL).floor() as i32);
        (-k..=k).any(|i| (-k..=k).any(|j| self.cells.contains_key(&(cx + i, cz + j))))
    }
}

/// `.tro` bytes of a strip of n vertices.
fn tro_bytes_strip(n: usize) -> usize {
    let t = n.saturating_sub(2);
    24 * (t / 2) + 20 * (t % 2) + 8 * n
}

/// PS1 faces a triangle becomes when its UVs span more than one repeat.
fn uv_pieces(uv: [[f32; 2]; 3], wrap: [u32; 2]) -> usize {
    let span = |k: usize| {
        let a = uv.iter().map(|x| x[k]).fold(f32::MAX, f32::min);
        let b = uv.iter().map(|x| x[k]).fold(f32::MIN, f32::max);
        ((b - 1e-3).floor() - (a + 1e-3).floor()).max(0.0) as usize + 1
    };
    let su = if super::model::repeats(wrap[0]) { span(0) } else { 1 };
    let sv = if super::model::repeats(wrap[1]) { span(1) } else { 1 };
    su * sv
}

/// A course model mesh's kind by its texture and shape.
fn classify(tris: &[Tri], info: Option<&TexInfo>, rg: &RoadGrid) -> &'static str {
    if let Some(t) = info
        && (t.cut || t.blend)
    {
        return if t.green { "trees" } else { "props" };
    }
    let (mut ny, mut area) = (0f32, 0f32);
    let (mut ymin, mut ymax) = (f32::MAX, f32::MIN);
    let (mut on, mut n, mut near) = (0usize, 0usize, 0usize);
    let mut uv_in = true;
    for t in tris {
        let (a, b, c) = (t[0].0, t[1].0, t[2].0);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cr = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
        area += l / 2.0;
        ny += cr[1].abs() / 2.0;
        for k in t {
            ymin = ymin.min(k.0[1]);
            ymax = ymax.max(k.0[1]);
            n += 1;
            if let Some(h) = rg.height(k.0[0], k.0[2])
                && (k.0[1] - h).abs() < 0.6
            {
                on += 1;
            }
            if rg.near(k.0[0], k.0[2], 12.0) {
                near += 1;
            }
            if k.1[0] < -0.02 || k.1[0] > 1.02 || k.1[1] < -0.02 || k.1[1] > 1.02 {
                uv_in = false;
            }
        }
    }
    let flat = area > 0.0 && ny / area > 0.8;
    if flat && on * 10 >= n * 6 {
        return "road";
    }
    if flat {
        return "ground";
    }
    let tall = ymax - ymin;
    if uv_in && area < 80.0 && info.is_some_and(|t| !t.cut) && tris.len() <= 16 {
        return "signs";
    }
    if tall <= 3.0 && near * 2 >= n {
        return "walls";
    }
    "buildings"
}

/// A packet's material tag (appended to the texture's key): `#G`, then `b` and the ALPHA byte when PRIM.ABE blends
/// it and the alpha test passes every pixel, `z` when depth writes are off, `c` when FBMSK writes color only.
pub fn gs_tag(blends: bool, gs: &GsState) -> String {
    let mut t = String::new();
    if blends && gs.test_passes_all() {
        t += &format!("b{:02X}", gs.alpha);
    }
    if !gs.zwrite {
        t.push('z');
    }
    if gs.fbmsk == super::model::FBMSK_COLOR_ONLY {
        t.push('c');
    }
    if t.is_empty() { t } else { format!("#G{t}") }
}

/// The state a [`gs_tag`] names: (drawn blended, ALPHA, depth write). None: no tag.
pub fn parse_gs_tag(name: &str) -> Option<(bool, u8, bool)> {
    let t = name.split('#').find_map(|m| m.strip_prefix('G'))?;
    let (blended, alpha, rest) = match t.chars().next() {
        Some('b') if t.len() >= 3 => (true, u8::from_str_radix(&t[1..3], 16).ok()?, &t[3..]),
        _ => (false, super::model::ALPHA_NORMAL, t),
    };
    Some((blended, alpha, !rest.contains('z')))
}

/// A packet left out: one that writes the frame's alpha only, or a blend weighted by the frame's alpha.
fn gs_left_out(blends: bool, gs: &GsState) -> bool {
    gs.fbmsk & 0x00FF_FFFF == 0x00FF_FFFF || (blends && gs.by_dest_alpha())
}

/// A packet whose every pixel fails its chunk's alpha test and is dropped (TEST.AFAIL KEEP), so GT3 draws nothing of
/// it (POPFIX: gt3-l-circle100-wet1's night light shafts, white textures at vertex alpha 0 to 20 under the node's
/// GREATER 0x20, drew as white boxes). The GS's fragment alpha is the texel's times the vertex's (`At Af >> 7`,
/// MODULATE), Gouraud between the vertices, so its largest is the texture's highest texel by the vertex alphas'
/// highest. Only GREATER and GEQUAL are read; a vertex with no color (a lit packet) keeps the packet.
fn fails_everywhere(gs: &GsState, info: Option<&TexInfo>, verts: &[super::model::Vertex]) -> bool {
    if gs.test_passes_all() || gs.afail != 0 || verts.is_empty() {
        return false;
    }
    let Some(af) = verts.iter().map(|v| v.c.map(|c| u32::from(c[3]))).max().flatten() else {
        return false;
    };
    if verts.iter().any(|v| v.c.is_none()) {
        return false;
    }
    // the texel alpha in GS units (stored doubled); untextured: the vertex alpha alone
    let at = info.map_or(0x80, |t| u32::from(t.top) / 2);
    let a = (at * af) >> 7;
    let r = u32::from(gs.atst.1);
    match gs.atst.0 {
        6 => a <= r,
        5 => a < r,
        _ => false,
    }
}

/// A vertex color: rgb the GS bytes / 255 (none: 0x80), alpha the GS alpha (0x80 = 1.0, at most 1.0); an added
/// packet has its rgb weighted by the alpha and alpha 1.
fn col_gs(c: Option<[u8; 4]>, adds: bool) -> [f32; 4] {
    let has = c.is_some();
    let c = c.unwrap_or([0x80; 4]);
    let a = (f32::from(c[3]) / 128.0).min(1.0);
    if adds {
        [
            f32::from(c[0]) * a / 255.0,
            f32::from(c[1]) * a / 255.0,
            f32::from(c[2]) * a / 255.0,
            1.0,
        ]
    } else {
        [
            f32::from(c[0]) / 255.0,
            f32::from(c[1]) / 255.0,
            f32::from(c[2]) / 255.0,
            if has { a } else { 1.0 },
        ]
    }
}

/// A `GTM1` material record (20 words) as lit terms under color scale `scale`: Ma words 0..2, Md 4..6, Ms 8..10, Me
/// 12..14, the shininess 16 (the exponent 4 below 6, 8 below 12, else 16).
pub fn lit_terms(w: &[u32; 20], scale: f32) -> LitTerms {
    let row = |o: usize| -> [f32; 3] { std::array::from_fn(|k| f32::from_bits(w[o + k])) };
    let sh = f32::from_bits(w[16]);
    LitTerms {
        ambient: row(0),
        diffuse: row(4),
        specular: row(8),
        emission: row(12),
        power: if sh < 6.0 {
            4.0
        } else if sh < 12.0 {
            8.0
        } else {
            16.0
        },
        scale,
    }
}

/// Texture set numbering across models: course 0.., light 100.., sky 200.., far 300...
fn set_base(label: &str) -> usize {
    match label {
        "course" => 0,
        "light" => 100,
        "sky" => 200,
        "far" => 300,
        _ => 400,
    }
}

/// The objects' shared state: the road grid and the textures met so far.
pub struct Ctx {
    pub rg: RoadGrid,
    pub infos: HashMap<(usize, usize), TexInfo>,
}

/// Each mesh's draw rank: its first place in the node programs (nodes in order, each program's ops in order, the
/// draws op 0x04, 0x05 and 0x35), meshes no program draws after the rest in mesh order.
pub fn draw_ranks(m: &Model) -> Vec<u64> {
    let mut rank: Vec<Option<u64>> = vec![None; m.meshes.len()];
    let mut next = 0u64;
    for n in &m.nodes {
        for (op, a) in &n.ops {
            let u16a = |k: usize| usize::from(u16::from_le_bytes([a[k], a[k + 1]]));
            let (base, count) = match op {
                0x04 if !a.is_empty() => (usize::from(a[0]), 1),
                0x05 if a.len() >= 2 => (u16a(0), 1),
                0x35 if a.len() >= 4 => (u16a(0), u16a(2)),
                _ => continue,
            };
            for r in rank.iter_mut().take((base + count).min(m.meshes.len())).skip(base) {
                if r.is_none() {
                    *r = Some(next);
                    next += 1;
                }
            }
        }
    }
    rank.iter()
        .enumerate()
        .map(|(mi, r)| r.unwrap_or(next + mi as u64))
        .collect()
}

/// Model `m`'s objects (`label`: its name; `fixed_kind`: every object's kind, else by [`classify`]).
pub fn model_objects(
    m: &Model,
    label: &'static str,
    fixed_kind: Option<&'static str>,
    ctx: &mut Ctx,
    objs: &mut Vec<Object>,
) {
    // which node first draws each mesh, with which set
    let mut owner: Vec<Option<(usize, Option<u8>)>> = vec![None; m.meshes.len()];
    for (ni, n) in m.nodes.iter().enumerate() {
        for &(mi, s) in &n.draws {
            if mi < owner.len() && owner[mi].is_none() {
                owner[mi] = Some((ni, s));
            }
        }
    }
    let ranks = draw_ranks(m);
    let culled = m.back_culled();
    let full = m.draw_states_sets();
    let states: Vec<Option<GsState>> = full.iter().map(|x| x.map(|x| x.0)).collect();
    for (mi, f) in full.iter().enumerate() {
        if let (None, Some((_, Some(s), ni))) = (owner[mi], f) {
            owner[mi] = Some((*ni, Some(*s)));
        }
    }
    for (mi, mesh) in m.meshes.iter().enumerate() {
        let (node, set) = match owner[mi] {
            Some((n, s)) => (Some(n), s.map(usize::from)),
            None => (None, if m.sets.len() == 1 { Some(0) } else { None }),
        };
        let set = set.filter(|&s| s < m.sets.len() && !m.sets[s].textures.is_empty());
        let mut by_kind: BTreeMap<&'static str, Object> = BTreeMap::new();
        for (pi, p) in mesh.packets.iter().enumerate() {
            // second passes (texture word 0x800 and up): not geometry of their own
            if p.tex >= 0x800 {
                continue;
            }
            let ti = p
                .tex_index()
                .filter(|&i| set.is_some_and(|s| i < m.sets[s].textures.len()));
            let key_tex = match (set, ti) {
                (Some(s), Some(i)) => {
                    let gk = (set_base(label) + s, i);
                    ctx.infos
                        .entry(gk)
                        .or_insert_with(|| tex_info(set_base(label) + s, i, &m.sets[s].textures[i]));
                    Some(gk)
                }
                _ => None,
            };
            let info = key_tex.and_then(|k| ctx.infos.get(&k)).cloned();
            let st = states.get(mi).copied().flatten();
            let gs = st.unwrap_or_default();
            if st.is_some() && (gs_left_out(p.blends(), &gs) || fails_everywhere(&gs, info.as_ref(), &p.verts)) {
                continue;
            }
            let tag = if st.is_some() {
                gs_tag(p.blends(), &gs)
            } else {
                String::new()
            };
            let adds = st.is_some() && p.blends() && gs.test_passes_all() && gs.adds();
            // a lit chunk's packet with normals and a material: colored by the course's scene lights (VU1 lit
            // program), its material key marked with the material
            let lm = usize::from((p.tex >> 9) & 0x7F);
            let lit = (mesh.lit() && lm > 0 && lm != 0x7F && p.verts.iter().all(|v| v.n.is_some()))
                .then(|| m.materials.get(lm - 1))
                .flatten()
                .map(|w| (lm, lit_terms(w, mesh.lit_scale())));
            let mut tris = Vec::new();
            let mut keys = Vec::new();
            for (ti, t) in p.triangles().into_iter().enumerate() {
                keys.push((ranks[mi] << 32) | ((pi.min(0xFFFF) as u64) << 16) | ti.min(0xFFFF) as u64);
                let c = |i: usize| {
                    let v = &p.verts[i];
                    (v.p, v.uv, col_gs(v.c, adds))
                };
                tris.push([c(t[0]), c(t[1]), c(t[2])]);
            }
            if tris.is_empty() {
                continue;
            }
            let kind = fixed_kind.unwrap_or_else(|| classify(&tris, info.as_ref(), &ctx.rg));
            let mut mat = match &info {
                Some(i) => format!("gt3:{}{tag}", i.key),
                None => format!("gt3:untextured{tag}"),
            };
            if let Some(m) = alpha_mark(label, st.as_ref(), p.blends(), info.as_ref()) {
                mat.push_str(&m);
            }
            if let Some((lm, _)) = lit {
                mat.push_str(&format!("@L{lm}{}", if mesh.lit_scale() != 1.0 { "s" } else { "" }));
            }
            if culled.get(mi).copied().unwrap_or(false) {
                mat.push_str(CULL_MARK);
            }
            let wrap = info.as_ref().map_or([1, 1], |i| i.wrap);
            let over: usize = tris.iter().map(|t| uv_pieces([t[0].1, t[1].1, t[2].1], wrap) - 1).sum();
            let o = by_kind.entry(kind).or_insert_with(|| Object {
                name: String::new(),
                kind,
                model: label,
                node,
                mesh: Some(mi),
                set,
                prims: BTreeMap::new(),
                order: BTreeMap::new(),
                lit: BTreeMap::new(),
                textures: BTreeSet::new(),
                strips_verts: 0,
                tro_bytes: 0,
                uv_over: 0,
            });
            if let Some(i) = &info {
                o.textures.insert(i.key.clone());
            }
            o.strips_verts += p.verts.len();
            o.tro_bytes += p.strips.iter().map(|&n| tro_bytes_strip(n)).sum::<usize>();
            o.uv_over += over;
            if let Some((_, terms)) = lit {
                let normals = p
                    .triangles()
                    .into_iter()
                    .map(|t| t.map(|i| p.verts[i].n.unwrap_or_default()));
                o.lit
                    .entry(mat.clone())
                    .or_insert_with(|| (Vec::new(), terms))
                    .0
                    .extend(normals);
            }
            o.order.entry(mat.clone()).or_default().extend(keys);
            o.prims.entry(mat).or_default().extend(tris);
        }
        for (_, mut o) in by_kind {
            o.name = format!(
                "{}.{}.n{}.m{:03}",
                o.kind,
                label,
                node.map_or_else(|| "-".to_string(), |n| format!("{n:03}")),
                mi
            );
            objs.push(o);
        }
    }
}

/// The road pieces as `collision` objects (one per piece, material `gt3:road-surface`).
pub fn road_objects(road: &Road, objs: &mut Vec<Object>) {
    for (i, p) in road.pieces.iter().enumerate() {
        let mut tris = Vec::new();
        for (t, _, _) in &p.tris {
            let c = |k: u16| {
                (
                    p.verts.get(usize::from(k)).copied().unwrap_or_default(),
                    [0f32, 0f32],
                    [1f32; 4],
                )
            };
            tris.push([c(t[0]), c(t[1]), c(t[2])]);
        }
        let mut prims = BTreeMap::new();
        prims.insert(ROAD_SURFACE.to_string(), tris);
        objs.push(Object {
            name: format!("collision.road.p{i:03}"),
            kind: "collision",
            model: "road",
            node: None,
            mesh: None,
            set: None,
            prims,
            order: BTreeMap::new(),
            lit: BTreeMap::new(),
            textures: BTreeSet::new(),
            strips_verts: p.verts.len(),
            tro_bytes: 0,
            uv_over: 0,
        });
    }
}

/// The material key mark (last in the key) of a packet GT3 draws with its back faces culled
/// ([`Model::back_culled`]): its material is a single-sided copy named with `#C`.
pub const CULL_MARK: &str = "!C";

/// The road surface objects' material key.
pub const ROAD_SURFACE: &str = "gt3:road-surface";

/// Every object of a course: the course model's, the light model's (`lod`), the far scenery's, the sky's and the
/// road's; and the textures they use, by key.
pub fn objects(
    main: &Model,
    light: Option<&Model>,
    far: Option<&Model>,
    sky: Option<&Model>,
    road: &Road,
) -> (Vec<Object>, BTreeMap<String, TexInfo>) {
    let mut ctx = Ctx {
        rg: RoadGrid::new(road),
        infos: HashMap::new(),
    };
    let mut objs = Vec::new();
    model_objects(main, "course", None, &mut ctx, &mut objs);
    if let Some(m) = light {
        model_objects(m, "light", Some("lod"), &mut ctx, &mut objs);
    }
    if let Some(m) = far {
        model_objects(m, "far", Some("far"), &mut ctx, &mut objs);
    }
    if let Some(m) = sky {
        model_objects(m, "sky", Some("sky"), &mut ctx, &mut objs);
    }
    road_objects(road, &mut objs);
    let infos = ctx.infos.into_values().map(|i| (i.key.clone(), i)).collect();
    (objs, infos)
}

/// An object's node extras: its budget readout, compact JSON with sorted keys.
pub fn extras(o: &Object, infos: &BTreeMap<String, TexInfo>, users: &BTreeMap<String, usize>) -> String {
    let tex_bytes = |k: &str| -> (usize, usize) {
        match infos.get(k) {
            Some(i) => ((i.w * i.h / 2) as usize + 64, (i.w * i.h / 16) as usize + 16),
            None => (0, 0),
        }
    };
    let faces = o.faces();
    let (tb, ps1) = o
        .textures
        .iter()
        .map(|k| tex_bytes(k))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let excl: usize = o
        .textures
        .iter()
        .filter(|k| users.get(*k) == Some(&1))
        .map(|k| tex_bytes(k).1)
        .sum();
    let opt = |x: Option<usize>| x.map_or_else(|| "null".to_string(), |v| v.to_string());
    let textures = o.textures.iter().cloned().collect::<Vec<_>>().join(" ");
    format!(
        "{{\"gt3_faces\":{faces},\"gt3_kind\":\"{}\",\"gt3_mesh\":{},\"gt3_model\":\"{}\",\"gt3_node\":{},\"gt3_set\":{},\
         \"gt3_strip_vertices\":{},\"gt3_texture_bytes\":{tb},\"gt3_textures\":\"{textures}\",\"keep\":true,\
         \"ps1_faces_est\":{},\"ps1_vram_halfwords_exclusive\":{excl},\"ps1_vram_halfwords_half_size\":{ps1},\
         \"tro_bytes_est\":{}}}",
        o.kind,
        opt(o.mesh),
        o.model,
        opt(o.node),
        opt(o.set),
        o.strips_verts,
        faces + o.uv_over,
        o.tro_bytes
    )
}

/// How many objects use each texture key.
pub fn users(objs: &[Object]) -> BTreeMap<String, usize> {
    let mut u: BTreeMap<String, usize> = BTreeMap::new();
    for o in objs {
        for t in &o.textures {
            *u.entry(t.clone()).or_default() += 1;
        }
    }
    u
}

#[cfg(test)]
mod tests;
