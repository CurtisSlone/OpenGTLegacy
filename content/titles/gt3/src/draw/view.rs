//! A GT3 car's view: one light set of a car file (`day`: `cars/day/<model>`; `dusk`: `cars/eve/<model>`) as the
//! drawing pieces legacy's car view held (meshes of primitives per level of detail, the shadow, the four wheels,
//! materials with GS-state tags, textures as decoded pictures, the paints as variants), built in memory with no
//! file in between. [`super::load`] reads it.
//!
//! What the view draws: nodes 0 and 1 of each level of detail (the body; node 1's light shadow is left out,
//! [`is_light_shadow_mesh`]), every switch case 0 / 1 of
//! the brake switch (the lit lenses while braking, the unbraked lenses while not) and the default path; each packet
//! by its GS state ([`Pass`]): the reflection passes as reflection passes, the alpha test at the program's reference,
//! blends by PRIM.ABE and ALPHA, the alpha-only and depth-only passes left out, the specular overlays and glints
//! added. The dusk set also draws node 5 (the headlamp pool) and its self-lit lamp packets unlit. The shadow is node
//! 6 of LOD 0. The wheels: GT3's own wheel model scaled by `R - 0.75 sw` at the tire's outer side, with GT3's tire
//! built at race detail 0, placed from the car database (wheelbase, track, tire size; [`Axle`]).

use std::collections::{BTreeMap, HashSet};

use ovol::format::Error;
use ovol::models::records::car::LitMaterial;
use ovol::models::records::material::Wrap;

use crate::course::model::repeats;

use super::files::{CarFile, Entry, Lamps, Mesh, Model, Picture, colored, picture};
use super::gs::Gs;
use super::scene::{Draw, GsState, all_draws, packet_prim, packet_tris};

/// One primitive: triangles with one material and its paint variants.
#[derive(Clone, Debug, Default)]
pub struct Prim {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub col: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
    pub material: Option<usize>,
    /// (paint, material) pairs.
    pub variants: Vec<(usize, usize)>,
}

/// A view material's alpha mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    Opaque,
    Mask(f32),
    Blend,
}

/// A view material.
#[derive(Clone, Debug, PartialEq)]
pub struct VMat {
    pub name: String,
    /// The view texture (one per material made).
    pub texture: Option<usize>,
    pub alpha: AlphaMode,
    /// Drawn added.
    pub add: bool,
    pub depth_write: Option<bool>,
    /// The texture swapped in while the brake flag is set.
    pub alt: Option<usize>,
    /// The texture's wrap per axis (u, v): its GS CLAMP register, as a course's ([`crate::course::model::repeats`]).
    pub wrap: [Wrap; 2],
    /// Only the front faces show: GT3 draws the mesh with its back faces culled ([`GsState::cull`]).
    pub culled: bool,
}

/// A view mesh.
#[derive(Clone, Debug, Default)]
pub struct VMesh {
    pub name: String,
    pub prims: Vec<Prim>,
}

/// A placed mesh: the view's node that draws it.
#[derive(Clone, Debug)]
pub struct VNode {
    pub name: String,
    pub mesh: usize,
    /// Its parent wheel's translation (None: at the car's origin).
    pub at: Option<[f32; 3]>,
    /// The node's extras, as written.
    pub extras: String,
}

/// A wheel node: its place, translation, radius and the nodes under it.
#[derive(Clone, Debug)]
pub struct VWheel {
    pub place: u8,
    pub at: [f32; 3],
    pub radius: f32,
    pub nodes: Vec<usize>,
}

/// A light set's view.
#[derive(Default)]
pub struct View {
    pub materials: Vec<VMat>,
    /// Per view texture: its picture (index into `pictures`).
    pub textures: Vec<usize>,
    pub pictures: Vec<Picture>,
    pub meshes: Vec<VMesh>,
    /// The placed meshes in the view's node order.
    pub nodes: Vec<VNode>,
    /// The levels of detail named (`lod0`..).
    pub lods: usize,
    pub wheels: Vec<VWheel>,
    /// The paint names.
    pub variants: Vec<String>,
    /// The body model's lighting materials per paint (its material sets; the current set alone when it has none).
    pub lit: Vec<Vec<LitMaterial>>,
}

/// A `GTM1` material record (20 words: ambient, diffuse, specular, emission, shininess, flags) as a lighting
/// material.
pub fn lit_material(w: &[u32; 20]) -> LitMaterial {
    let v = |o: usize| -> [f32; 4] { std::array::from_fn(|k| f32::from_bits(w[o + k])) };
    LitMaterial {
        ambient: v(0),
        diffuse: v(4),
        specular: v(8),
        emission: v(12),
        shininess: f32::from_bits(w[16]),
        lamp: w[17] & 1 != 0,
    }
}

/// Where the four wheels sit (meters; GT3 cars face -z, +x the car's right).
#[derive(Clone, Copy, Debug)]
pub struct Axle {
    pub z: f32,
    /// Half the tread (racing modify +50 / +52).
    pub x: f32,
    /// The hub's inset per side (racing modify +61 / +62): the wheel centers at +-(x - inset).
    pub inset: f32,
    pub radius: f32,
    pub rim_radius: f32,
    pub width: f32,
}

/// How one packet draws, from its chunk kind, its GIF PRIM and the node program's GS state.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pass {
    Skip,
    Refl { date: bool },
    Opaque { cut: Option<f32>, zwrite: bool },
    Blend { add: bool, zwrite: bool },
    Spec,
}

impl Pass {
    fn of(kind: u8, prim: u16, gs: &GsState) -> Pass {
        if gs.fbmsk == 0x00FF_FFFF || gs.fbmsk == 0xFFFF_FFFF {
            return Pass::Skip;
        }
        // the glints (kind 4) are kept as specular overlays
        if kind == 4 {
            return Pass::Spec;
        }
        if kind == 2 {
            return Pass::Refl { date: gs.date };
        }
        let zwrite = !gs.zmsk;
        if prim & 0x40 != 0 {
            return match gs.alpha {
                // a specular overlay on a lit packet; else not drawn
                0x58 if kind == 1 => Pass::Spec,
                0x58 => Pass::Skip,
                0x48 => Pass::Blend { add: true, zwrite },
                _ => Pass::Blend { add: false, zwrite },
            };
        }
        // the texel alpha is the GS alpha x 2: GREATER r passes from 2r + 2, GEQUAL r from 2r
        let r = f32::from(gs.aref);
        let cut = if !gs.ate {
            None
        } else {
            match gs.atst {
                6 => Some((2.0 * r + 1.5) / 255.0),
                5 if gs.aref > 0 => Some((2.0 * r - 0.5) / 255.0),
                _ => None,
            }
        };
        Pass::Opaque { cut, zwrite }
    }

    fn tag(&self) -> String {
        match *self {
            Pass::Spec => "sp".into(),
            Pass::Skip => "skip".into(),
            Pass::Refl { .. } => "refl".into(),
            Pass::Opaque { cut, zwrite } => format!(
                "o{}{}",
                cut.map(|c| format!("c{:.0}", c * 255.0)).unwrap_or_default(),
                if zwrite { "" } else { "z" }
            ),
            Pass::Blend { add, zwrite } => {
                format!("b{}{}", if add { "a" } else { "" }, if zwrite { "" } else { "z" })
            }
        }
    }
}

/// The name of a reflection pass with the program's reflection rows (C0, C1), the car data's usual (1, 0.8) plain.
/// Tagged with its GS state: ALPHA 0x58 (`#sp`: the environment map added, weighted by the frame's alpha, which the
/// body pass wrote from its texels) and no depth writes (`z`). Untagged, it read as an opaque lit material and drew
/// over the body (the closed wheel arches of `gt3-am0006`).
fn reflection_pass_name(rows: (f32, f32)) -> String {
    const REFLECTION_PASS: &str = "gt3:plain:lit#spz";
    if (rows.0 - 1.0).abs() < 0.005 && (rows.1 - 0.8).abs() < 0.005 {
        REFLECTION_PASS.to_string()
    } else {
        format!("{REFLECTION_PASS}#f{:.2},{:.2}", rows.0, rows.1)
    }
}

/// GT3's light shadow: a mesh whose every packet is blended (PRIM.ABE) with every vertex black, alpha at most 0x80
/// (the coverage; 0 at the outer edge). Node 1 of the body holds it in every level of detail (chunk kind 5 on 264 of
/// 273 cars, kind 0 on a few; untextured but for 9 cars whose packets name a texture under the black), drawn with
/// alpha writes masked, no depth writes and no alpha test. GT3 draws it sheared onto the ground along the course's
/// car light (GT3 Revisited car_model.md, facts); drawn where it lies it is a see-through black shell from the roof
/// line to the road. Legacy left it out of the body levels (gt2-ovol `render::light_shadow_out`, its),
/// as GT4's model 1 is (`title_gt4` `Batch::is_light_shadow`). Node 1 also holds real body
/// parts on two cars (`fo0024`, `ro0003`: lit, textured, opaque), which this leaves alone.
pub fn is_light_shadow_mesh(mesh: &Mesh) -> bool {
    let mut any = false;
    for p in &mesh.packets {
        let t = packet_tris(p);
        if t.tris.is_empty() {
            continue;
        }
        any = true;
        if packet_prim(p).unwrap_or(0) & 0x40 == 0
            || !t
                .verts
                .iter()
                .all(|v| v.c.is_some_and(|c| c[0] == 0 && c[1] == 0 && c[2] == 0 && c[3] <= 0x80))
        {
            return false;
        }
    }
    any
}

fn apply(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}

/// A draw under a switch case that only repeats the code after the switch (every branch runs on to where they
/// meet, so the walk lists those draws under each case and again after it).
fn after_switch(d: &Draw, all: &[Draw]) -> bool {
    d.cases.iter().enumerate().any(|(k, &(v, c))| {
        c != u8::MAX
            && all.iter().any(|e| {
                e.node == d.node
                    && e.mesh == d.mesh
                    && e.set == d.set
                    && e.lod == d.lod
                    && e.gs == d.gs
                    && e.cases.len() == d.cases.len()
                    && e.cases.iter().enumerate().all(|(j, &x)| {
                        if j == k {
                            x == (v, u8::MAX)
                        } else {
                            Some(&x) == d.cases.get(j)
                        }
                    })
            })
    })
}

type MatKey = (String, bool, bool, bool);

/// The view under construction.
struct Builder<'a> {
    v: View,
    /// Which light set (`day`, `dusk`): the texture names' prefix.
    set: &'a str,
    /// (set name, kind, set, texture, tex0) -> (file name, picture).
    files: BTreeMap<(char, usize, usize, u64), (String, usize)>,
    /// A picture per file name.
    by_name: BTreeMap<String, usize>,
    /// Per picture: its texture's wrap.
    wraps: BTreeMap<usize, [Wrap; 2]>,
    by: BTreeMap<MatKey, usize>,
    plain: BTreeMap<(bool, bool), usize>,
    /// By picture, pass tag, lit and culled.
    gs: BTreeMap<(String, String, bool, bool), usize>,
}

/// A file: its name and whether its texels have cut-outs (mask) or partial alpha (blend).
type File = (String, bool, bool);

/// The wrap per axis (u, v) of a GS CLAMP register: WMS in bits 0 and 1, WMT in bits 2 and 3 ([`repeats`]).
fn clamp_wrap(clamp: u64) -> [Wrap; 2] {
    [0, 2].map(|at| if repeats(((clamp >> at) & 3) as u32) { Wrap::Repeat } else { Wrap::Clamp })
}

impl Builder<'_> {
    /// The file of texture `e` of a set (its TEX0 and CLAMP words).
    fn file(&mut self, kind: char, set: usize, idx: usize, e: Entry, color: Option<usize>, gs: &Gs) -> File {
        let tex0 = e.tex0;
        let key = (kind, set, idx, tex0);
        let pi = match self.files.get(&key) {
            Some((_, p)) => *p,
            None => {
                let name = match color {
                    None => format!("textures/{}_{kind}{set}_t{:03}.png", self.set, idx + 1),
                    Some(c) => format!("textures/{}_{kind}{set}_t{:03}_c{c}.png", self.set, idx + 1),
                };
                let p = self.picture(&name, || picture(gs, tex0));
                self.wraps.insert(p, clamp_wrap(e.clamp));
                self.files.insert(key, (name, p));
                p
            }
        };
        let name = self.files.get(&key).map(|f| f.0.clone()).unwrap_or_default();
        let p = &self.v.pictures[pi];
        (name, p.clear > 0, p.partial > p.clear && p.partial > 0)
    }

    fn picture(&mut self, name: &str, make: impl FnOnce() -> Picture) -> usize {
        if let Some(&p) = self.by_name.get(name) {
            return p;
        }
        self.v.pictures.push(make());
        let p = self.v.pictures.len() - 1;
        self.by_name.insert(name.to_string(), p);
        p
    }

    /// A new view texture showing file `f`.
    fn texture(&mut self, f: &str) -> usize {
        let p = self.by_name.get(f).copied().unwrap_or(0);
        self.v.textures.push(p);
        self.v.textures.len() - 1
    }

    fn push(&mut self, mut m: VMat) -> usize {
        let picture = m.texture.and_then(|t| self.v.textures.get(t));
        m.wrap = picture.and_then(|p| self.wraps.get(p)).copied().unwrap_or(m.wrap);
        self.v.materials.push(m);
        self.v.materials.len() - 1
    }

    fn stem(f: &str) -> &str {
        f.trim_start_matches("textures/").trim_end_matches(".png")
    }

    /// A textured material (`lit` keeps them apart).
    fn material(&mut self, f: File, lit: bool) -> usize {
        let key = (f.0.clone(), f.1, f.2, lit);
        if let Some(&k) = self.by.get(&key) {
            return k;
        }
        let t = self.texture(&f.0);
        let alpha = if f.2 {
            AlphaMode::Blend
        } else if f.1 {
            AlphaMode::Mask(0.5)
        } else {
            AlphaMode::Opaque
        };
        let k = self.push(VMat {
            name: format!("gt3:{}", Self::stem(&f.0)),
            texture: Some(t),
            alpha,
            add: false,
            depth_write: None,
            alt: None,
            wrap: [Wrap::Clamp; 2],
            culled: false,
        });
        self.by.insert(key, k);
        k
    }

    /// The untextured material (vertex colors); `blend`: the vertex alphas are partial.
    fn plain_material(&mut self, lit: bool, blend: bool) -> usize {
        if let Some(&k) = self.plain.get(&(lit, blend)) {
            return k;
        }
        let k = self.push(VMat {
            name: format!(
                "gt3:plain{}{}",
                if lit { ":lit" } else { "" },
                if blend { ":blend" } else { "" }
            ),
            texture: None,
            alpha: if blend { AlphaMode::Blend } else { AlphaMode::Opaque },
            add: false,
            depth_write: None,
            alt: None,
            wrap: [Wrap::Clamp; 2],
            culled: false,
        });
        self.plain.insert((lit, blend), k);
        k
    }

    /// The material of a packet drawn as `pass` (textured with `file`, or untextured).
    fn gs_material(
        &mut self,
        file: Option<&str>,
        lit: bool,
        pass: Pass,
        rows: (f32, f32),
        extra: &str,
        culled: bool,
    ) -> usize {
        if let Pass::Refl { .. } = pass {
            let name = reflection_pass_name(rows);
            let key = (String::new(), name.clone(), true, culled);
            if let Some(&k) = self.gs.get(&key) {
                return k;
            }
            let k = self.push(VMat {
                name,
                texture: None,
                alpha: AlphaMode::Blend,
                add: true,
                depth_write: Some(false),
                alt: None,
                wrap: [Wrap::Clamp; 2],
                culled,
            });
            self.gs.insert(key, k);
            return k;
        }
        let tag = format!("{}{extra}", pass.tag());
        let key = (file.unwrap_or("").to_string(), tag.clone(), lit, culled);
        if let Some(&k) = self.gs.get(&key) {
            return k;
        }
        let (name, texture) = match file {
            Some(f) => (format!("gt3:{}#{tag}", Self::stem(f)), Some(self.texture(f))),
            None => (format!("gt3:plain{}#{tag}", if lit { ":lit" } else { "" }), None),
        };
        let mut m = VMat {
            name,
            texture,
            alpha: AlphaMode::Opaque,
            add: false,
            depth_write: None,
            alt: None,
            wrap: [Wrap::Clamp; 2],
            culled,
        };
        match pass {
            Pass::Opaque { cut, zwrite } => {
                if let Some(c) = cut.filter(|_| file.is_some()) {
                    m.alpha = AlphaMode::Mask(c);
                }
                if !zwrite {
                    m.depth_write = Some(false);
                }
            }
            Pass::Spec => {
                m.alpha = AlphaMode::Blend;
                m.add = true;
                m.depth_write = Some(false);
            }
            Pass::Blend { add, zwrite } => {
                m.alpha = AlphaMode::Blend;
                m.add = add;
                if !zwrite {
                    m.depth_write = Some(false);
                }
            }
            _ => {}
        }
        let k = self.push(m);
        self.gs.insert(key, k);
        k
    }

    /// The triangles of one mesh draw, one primitive per (texture, lit), with the paint variants; GT3's runtime
    /// texture slot (texture word 0x1FF) bound to texture 0 of set `runtime`.
    #[allow(clippy::too_many_arguments)]
    fn draw_prims(
        &mut self,
        m: &Model,
        gss: &[Gs],
        kind: char,
        mesh: usize,
        slot: Option<u8>,
        colors: usize,
        xf: &dyn Fn([f32; 3]) -> [f32; 3],
        nf: &dyn Fn([f32; 3]) -> [f32; 3],
        runtime: Option<usize>,
    ) -> Result<Vec<Prim>, Error> {
        let set = slot.and_then(|s| m.tables.first().and_then(|t| t.get(usize::from(s)).copied().flatten()));
        let runtime = runtime.filter(|&s| m.sets.get(s).is_some_and(|t| !t.entries.is_empty()));
        let me = m.meshes.get(mesh).ok_or_else(|| Error(format!("no mesh {mesh}")))?;
        let mut by: BTreeMap<(Option<(usize, usize)>, bool), Prim> = BTreeMap::new();
        for p in &me.packets {
            let t = packet_tris(p);
            if t.tris.is_empty() {
                continue;
            }
            let tex = p.tex & 0x1FF;
            let ti = if tex == 0x1FF {
                runtime.map(|s| (s, 0))
            } else if tex == 0 {
                None
            } else {
                set.filter(|&s| m.sets.get(s).is_some_and(|x| usize::from(tex - 1) < x.entries.len()))
                    .map(|s| (s, usize::from(tex - 1)))
            };
            let lit = t.verts.iter().any(|v| v.n.is_some());
            let pr = by.entry((ti, lit)).or_default();
            let base = pr.pos.len() as u32;
            for v in &t.verts {
                pr.pos.push(xf(v.p));
                if let Some(n) = v.n {
                    pr.nrm.push(nf(n));
                }
                if let Some(c) = v.c {
                    pr.col.push(c.map(|x| (f32::from(x) / 128.0).min(1.0)));
                }
                pr.uv.push(v.uv);
            }
            for tr in &t.tris {
                pr.idx.extend(tr.iter().map(|&i| base + i));
            }
        }
        let mut out = Vec::new();
        for ((ti, lit), mut pr) in by {
            if !lit {
                pr.nrm.clear();
            }
            match ti {
                Some((s, i)) => {
                    let (Some(st), Some(g)) = (m.sets.get(s), gss.get(s)) else {
                        continue;
                    };
                    let e = st.entries.get(i).copied().unwrap_or_default();
                    let tex0 = e.tex0;
                    let f = self.file(kind, s, i, e, None, g);
                    pr.material = Some(self.material(f, lit));
                    let ncol = if Some(s) == set {
                        st.colors.as_ref().map_or(0, Vec::len).min(colors)
                    } else {
                        0
                    };
                    for c in 0..ncol {
                        let t0 = colored(st, c).get(i).copied().unwrap_or(tex0);
                        let f = self.file(kind, s, i, Entry { tex0: t0, ..e }, if t0 == tex0 { None } else { Some(c) }, g);
                        let k = self.material(f, lit);
                        pr.variants.push((c, k));
                    }
                }
                None => {
                    let blend = pr.col.len() == pr.pos.len() && pr.col.iter().any(|c| c[3] < 0.99);
                    pr.material = Some(self.plain_material(lit, blend));
                }
            }
            out.push(pr);
        }
        Ok(out)
    }

    /// One mesh draw by GT3's GS state: one primitive per (texture, lit, pass), each packet's [`Pass`] from the
    /// draw's state, its chunk kind and GIF PRIM. Reflection packets take their normals from the UV slot and their
    /// weight in the vertex color; a TEST.DATE reflection triangle an earlier pass drew (`seen`) is left out.
    /// `emissive` (the dusk set): a lit packet whose GTM1 material emits at least 0.5 (not a brake lamp material)
    /// is drawn unlit at that level.
    #[allow(clippy::too_many_arguments)]
    fn draw_prims_gs(
        &mut self,
        m: &Model,
        gss: &[Gs],
        kind: char,
        d: &Draw,
        colors: usize,
        xf: &dyn Fn([f32; 3]) -> [f32; 3],
        seen: &mut HashSet<[[i64; 3]; 3]>,
        emissive: bool,
    ) -> Result<Vec<Prim>, Error> {
        let set = d
            .set
            .and_then(|s| m.tables.first().and_then(|t| t.get(usize::from(s)).copied().flatten()));
        let mesh = m
            .meshes
            .get(d.mesh)
            .ok_or_else(|| Error(format!("no mesh {}", d.mesh)))?;
        let ck = (mesh.flags & 0xFF) as u8;
        let avg = |v: [f32; 4]| (v[0] + v[1] + v[2]) / 3.0;
        let rows = (avg(d.gs.c0), avg(d.gs.c1));
        type Group = (Option<(usize, usize)>, bool, String);
        let mut by: BTreeMap<Group, (Pass, Prim, String)> = BTreeMap::new();
        let q = |p: [f32; 3]| p.map(|x| (x * 10_000.0).round() as i64);
        for p in &mesh.packets {
            let t = packet_tris(p);
            if t.tris.is_empty() {
                continue;
            }
            let pass = Pass::of(ck, packet_prim(p).unwrap_or(0), &d.gs);
            if pass == Pass::Skip {
                continue;
            }
            let refl = matches!(pass, Pass::Refl { .. });
            let tex = p.tex & 0x1FF;
            let ti = if refl || tex == 0 || tex == 0x1FF {
                None
            } else {
                set.filter(|&s| m.sets.get(s).is_some_and(|x| usize::from(tex - 1) < x.entries.len()))
                    .map(|s| (s, usize::from(tex - 1)))
            };
            let mut lit = refl || t.verts.iter().any(|v| v.n.is_some());
            let mk = usize::from(p.tex >> 9) & 0x7F;
            let me = (emissive && lit && !refl && (1..=m.materials.len()).contains(&mk))
                .then(|| &m.materials[mk - 1])
                .filter(|r| r[17] & 1 == 0)
                .map(|r| (f32::from_bits(r[12]) + f32::from_bits(r[13]) + f32::from_bits(r[14])) / 3.0)
                .filter(|&e| e >= 0.5)
                .map(|e| e.min(1.0));
            if me.is_some() {
                lit = false;
            }
            let mtag = if lit && !refl && me.is_none() && (1..=m.materials.len()).contains(&mk) {
                format!("#m{mk}")
            } else {
                String::new()
            };
            let gl = if ck == 4 && pass == Pass::Spec { "#gl" } else { "" };
            let extra = format!("{gl}{mtag}{}", if me.is_some() { "+lamp" } else { "" });
            let tag = if refl {
                reflection_pass_name(rows)
            } else {
                format!("{}{extra}", pass.tag())
            };
            let (_, pr, _) = by
                .entry((ti, lit, tag))
                .or_insert_with(|| (pass, Prim::default(), extra.clone()));
            let base = pr.pos.len() as u32;
            for v in &t.verts {
                pr.pos.push(xf(v.p));
                if refl {
                    let n = v.un.unwrap_or([0.0, 1.0, 0.0]);
                    let (o, e) = (xf([0.0; 3]), xf(n));
                    let nn = [e[0] - o[0], e[1] - o[1], e[2] - o[2]];
                    let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt().max(1e-6);
                    pr.nrm.push(nn.map(|x| x / l));
                    let c = v.c.unwrap_or([0x80; 4]);
                    let w = ((f32::from(c[0]) + f32::from(c[1]) + f32::from(c[2])) / 3.0 / 128.0).min(1.0);
                    pr.col.push([w, w, w, w]);
                    pr.uv.push([0.0, 0.0]);
                    continue;
                }
                if let Some(e) = me {
                    pr.col.push([e, e, e, 1.0]);
                    pr.uv.push(v.uv);
                    continue;
                }
                if let Some(n) = v.n {
                    pr.nrm.push(n);
                }
                if let Some(c) = v.c {
                    pr.col.push(c.map(|x| (f32::from(x) / 128.0).min(1.0)));
                }
                pr.uv.push(v.uv);
            }
            for tr in &t.tris {
                if refl {
                    let mut k = [0, 1, 2].map(|i| q(pr.pos.get((base + tr[i]) as usize).copied().unwrap_or_default()));
                    k.sort();
                    let again = !seen.insert(k);
                    if again && matches!(pass, Pass::Refl { date: true }) {
                        continue;
                    }
                }
                pr.idx.extend(tr.iter().map(|&i| base + i));
            }
        }
        let mut out = Vec::new();
        for ((ti, lit, _), (pass, mut pr, extra)) in by {
            if pr.idx.is_empty() {
                continue;
            }
            if !lit {
                pr.nrm.clear();
            }
            match ti {
                Some((s, i)) => {
                    let (Some(st), Some(g)) = (m.sets.get(s), gss.get(s)) else {
                        continue;
                    };
                    let e = st.entries.get(i).copied().unwrap_or_default();
                    let tex0 = e.tex0;
                    let (f, _, _) = self.file(kind, s, i, e, None, g);
                    pr.material = Some(self.gs_material(Some(&f), lit, pass, rows, &extra, d.gs.cull));
                    let ncol = if Some(s) == set {
                        st.colors.as_ref().map_or(0, Vec::len).min(colors)
                    } else {
                        0
                    };
                    for c in 0..ncol {
                        let t0 = colored(st, c).get(i).copied().unwrap_or(tex0);
                        let (f, _, _) = self.file(kind, s, i, Entry { tex0: t0, ..e }, if t0 == tex0 { None } else { Some(c) }, g);
                        let k = self.gs_material(Some(&f), lit, pass, rows, &extra, d.gs.cull);
                        pr.variants.push((c, k));
                    }
                }
                None => pr.material = Some(self.gs_material(None, lit, pass, rows, &extra, d.gs.cull)),
            }
            out.push(pr);
        }
        Ok(out)
    }

    /// The transparent 1 x 1 picture (the brake layer's texture while the lamps are off) and its material.
    fn clear(&mut self) -> usize {
        let name = "textures/clear.png";
        self.picture(name, || Picture {
            w: 1,
            h: 1,
            rgba: vec![0; 4],
            clear: 1,
            partial: 0,
        });
        self.material((name.to_string(), true, false), false)
    }

    /// The brake switch's draws: case 1 (the lit lenses) transparent until the brake flag swaps the lens in, case
    /// 0 (the unbraked lenses) cleared while the flag is set. Untextured primitives are left out.
    fn brake(&mut self, ps: Vec<Prim>, brake: bool) -> Vec<Prim> {
        let cm = self.clear();
        let clear_tex = self.v.materials.get(cm).and_then(|m| m.texture);
        let mut keep = Vec::new();
        for mut p in ps {
            let Some(mi) = p.material else { continue };
            let Some(src) = self.v.materials.get(mi).cloned() else {
                continue;
            };
            let Some(t) = src.texture else { continue };
            if brake {
                let Some(mut m) = self.v.materials.get(cm).cloned() else {
                    continue;
                };
                m.name = format!("{} brake", src.name);
                m.add = src.add;
                m.depth_write = src.depth_write;
                m.culled = src.culled;
                m.alt = Some(t);
                p.material = Some(self.push(m));
                p.variants.clear();
            } else {
                let unbr = |b: &mut Self, k: usize| {
                    let mut m = b.v.materials.get(k).cloned().unwrap_or_else(|| src.clone());
                    m.name = format!("{} unbraked", m.name);
                    if m.alpha == AlphaMode::Opaque {
                        m.alpha = AlphaMode::Mask(0.002);
                    }
                    m.alt = clear_tex;
                    b.push(m)
                };
                p.material = Some(unbr(self, mi));
                p.variants = p.variants.iter().map(|&(c, k)| (c, unbr(self, k))).collect();
            }
            keep.push(p);
        }
        keep
    }
}

/// GT3's rim scale: `b = R - 0.75 sw`, `sw` = R - the rim radius.
pub fn rim_scale(a: &Axle) -> f32 {
    a.radius - 0.75 * (a.radius - a.rim_radius)
}

/// GT3's tire at race detail 0, in the right wheel's frame (+x outward), its axle along x: the outer sidewall a flat
/// ring 4 mm outboard of the rim face from the rim scale `b` to `R - h`, the shoulder a 45 degree chamfer to the
/// tread, the tread at `R` to the inner face; `h = 0.25 (R - b)`. Second: the black disc closing the inner face.
pub fn tire(a: &Axle, repeats: f32, n: usize) -> (Prim, Prim) {
    let (r, hw) = (a.radius, a.width / 2.0);
    let b = rim_scale(a);
    let h = 0.25 * (r - b);
    let xo = hw + 0.004;
    let s2 = std::f32::consts::FRAC_1_SQRT_2;
    let prof = [
        (xo, b, 1.0, 1.0, 0.0),
        (xo, r - h, 0.625, s2, s2),
        (xo - h, r, 0.5, 0.383, 0.924),
        (-hw, r, 0.0, 0.0, 1.0),
    ];
    let mut p = Prim::default();
    for i in 0..=n {
        let th = i as f32 / n as f32 * std::f32::consts::TAU;
        let (sn, cs) = th.sin_cos();
        for &(x, rr, t, nx, nr) in &prof {
            p.pos.push([x, rr * sn, rr * cs]);
            p.nrm.push([nx, nr * sn, nr * cs]);
            p.uv.push([i as f32 * repeats / n as f32, t]);
        }
    }
    let row = prof.len() as u32;
    for i in 0..n as u32 {
        for j in 0..row - 1 {
            let (a0, b0) = (i * row + j, (i + 1) * row + j);
            p.idx.extend_from_slice(&[a0, b0, a0 + 1, a0 + 1, b0, b0 + 1]);
        }
    }
    let mut d = Prim::default();
    d.pos.push([-hw, 0.0, 0.0]);
    d.col.push([0.0, 0.0, 0.0, 1.0]);
    d.uv.push([0.0, 0.0]);
    for i in 0..=n {
        let th = i as f32 / n as f32 * std::f32::consts::TAU;
        d.pos.push([-hw, r * th.sin(), r * th.cos()]);
        d.col.push([0.0, 0.0, 0.0, 1.0]);
        d.uv.push([0.0, 0.0]);
    }
    for i in 1..=n as u32 {
        d.idx.extend_from_slice(&[0, i, i + 1]);
    }
    (p, d)
}

/// The light sets.
pub const DAY: &str = "day";
/// The eve model's set (dusk and night courses).
pub const DUSK: &str = "dusk";

/// Which body meshes the levels of detail draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hull {
    /// The light shadow ([`is_light_shadow_mesh`]) left out.
    #[default]
    Out,
    /// Kept in place, as legacy's records (`ovol-v2-1203b`) hold it: for the reference comparisons.
    Kept,
}

/// Builds light set `set` of car file `cf`; `axles` places the wheels (None: no wheels); `hull` whether the light
/// shadow is drawn in the body levels.
pub fn build(cf: &CarFile, set: &str, axles: Option<(Axle, Axle)>, hull: Hull) -> Result<View, Error> {
    let m = &cf.body;
    let mut b = Builder {
        v: View::default(),
        set,
        files: BTreeMap::new(),
        by_name: BTreeMap::new(),
        wraps: BTreeMap::new(),
        by: BTreeMap::new(),
        plain: BTreeMap::new(),
        gs: BTreeMap::new(),
    };
    let ncolors = m
        .palettes
        .max(
            m.sets
                .iter()
                .filter_map(|s| s.colors.as_ref().map(Vec::len))
                .max()
                .unwrap_or(0),
        )
        .max(1);
    b.v.variants = (0..ncolors).map(|c| format!("paint {c} (?)")).collect();
    let sets = if m.material_sets.is_empty() {
        std::slice::from_ref(&m.materials)
    } else {
        &m.material_sets[..]
    };
    b.v.lit = sets.iter().map(|s| s.iter().map(lit_material).collect()).collect();
    let gss: Vec<Gs> = m.sets.iter().map(|s| s.gs()).collect();
    let draws = all_draws(m);
    // the eve model also draws node 5 (the headlamp pool) in every level of detail, and its lamps self-lit
    let pool = set != DAY;
    for lod in 0..3u8 {
        let mut prims: Vec<Prim> = Vec::new();
        let mut seen = HashSet::new();
        for d in draws
            .iter()
            .filter(|d| (d.node <= 1 && d.lod.unwrap_or(0) == lod) || (pool && d.node == 5))
        {
            if after_switch(d, &draws) {
                continue;
            }
            // the light shadow (node 1), which GT3 draws sheared onto the ground, not where it lies
            if hull == Hull::Out && d.node == 1 && m.meshes.get(d.mesh).is_some_and(is_light_shadow_mesh) {
                continue;
            }
            // switch variable 0 (the brake): case 1 the lit lenses while braking, case 0 the unbraked lenses
            if d.cases.iter().any(|&(v, c)| !(c == u8::MAX || (v == 0 && c <= 1))) {
                continue;
            }
            let brake = d.cases.iter().any(|&(v, c)| v == 0 && c == 1);
            let unbraked = d.cases.iter().any(|&(v, c)| v == 0 && c == 0);
            let mx = d.matrix;
            let xf = move |p: [f32; 3]| match &mx {
                Some(mm) => apply(mm, p),
                None => p,
            };
            let mut ps = b.draw_prims_gs(m, &gss, 's', d, ncolors, &xf, &mut seen, pool)?;
            if brake || unbraked {
                ps = b.brake(ps, brake);
            }
            prims.extend(ps);
        }
        b.v.meshes.push(VMesh {
            name: format!("lod{lod}"),
            prims,
        });
        let mesh = b.v.meshes.len() - 1;
        b.v.nodes.push(VNode {
            name: format!("lod{lod}"),
            mesh,
            at: None,
            extras: format!("{{\"source_lod\":{lod}}}"),
        });
    }
    b.v.lods = 3;
    // the shadow: node 6 of LOD 0
    let mut sp = Vec::new();
    for d in draws.iter().filter(|d| d.node == 6 && d.lod.unwrap_or(0) == 0) {
        sp.extend(b.draw_prims(m, &gss, 's', d.mesh, d.set, 0, &|p| p, &|n| n, None)?);
    }
    if !sp.is_empty() {
        b.v.meshes.push(VMesh {
            name: "shadow".into(),
            prims: sp,
        });
        let mesh = b.v.meshes.len() - 1;
        b.v.nodes.push(VNode {
            name: "shadow".into(),
            mesh,
            at: None,
            extras: String::new(),
        });
    }
    if let Some((fr, rr)) = axles {
        let wm = &cf.wheel;
        let wgs: Vec<Gs> = wm.sets.iter().map(|s| s.gs()).collect();
        let tgs = cf.tire.gs();
        let runtime = wm.tables.first().and_then(|t| t.get(1).copied().flatten());
        let repeats = cf.tire_head.clamp(1, 8) as f32;
        let wdraws = all_draws(wm);
        let mut meshes = Vec::new();
        for a in [fr, rr] {
            let mut rim = Vec::new();
            let tyre_mat = match cf.tire.entries.first() {
                Some(e) => {
                    let f = b.file('t', 0, 0, *e, None, &tgs);
                    Some(b.material(f, true))
                }
                None => None,
            };
            let rs = rim_scale(&a);
            let hw = a.width / 2.0;
            let xf = move |p: [f32; 3]| [-(p[0] * rs) + hw, p[1] * rs, -(p[2] * rs)];
            let nf = |n: [f32; 3]| [-n[0], n[1], -n[2]];
            let mut seen = HashSet::new();
            for d in wdraws.iter().filter(|d| d.lod == Some(0)) {
                // a reflection pass of the wheel (chunk kind 2) drawn as the body's are
                if wm.meshes.get(d.mesh).is_some_and(|me| me.flags & 0xFF == 2) {
                    // both sides, as the rim's other passes: one rim is drawn at both ends of an axle, mirrored
                    let mut d = d.clone();
                    d.gs.cull = false;
                    rim.extend(b.draw_prims_gs(wm, &wgs, 'w', &d, 0, &xf, &mut seen, false)?);
                    continue;
                }
                rim.extend(b.draw_prims(wm, &wgs, 'w', d.mesh, d.set, 0, &xf, &nf, runtime)?);
            }
            let (mut tp, mut inner) = tire(&a, repeats, 30);
            tp.material = tyre_mat;
            inner.material = Some(b.plain_material(false, false));
            b.v.meshes.push(VMesh {
                name: "rim".into(),
                prims: rim,
            });
            b.v.meshes.push(VMesh {
                name: "tire".into(),
                prims: vec![tp, inner],
            });
            meshes.push((b.v.meshes.len() - 2, b.v.meshes.len() - 1));
        }
        for (k, (a, left)) in [(fr, true), (fr, false), (rr, true), (rr, false)]
            .into_iter()
            .enumerate()
        {
            let (rim, tire) = meshes[k / 2];
            let hub = a.x - a.inset;
            let at = [if left { -hub } else { hub }, a.radius, a.z];
            let first = b.v.nodes.len();
            b.v.nodes.push(VNode {
                name: "rim".into(),
                mesh: rim,
                at: Some(at),
                extras: String::new(),
            });
            b.v.nodes.push(VNode {
                name: "tire".into(),
                mesh: tire,
                at: Some(at),
                extras: String::new(),
            });
            b.v.wheels.push(VWheel {
                place: k as u8,
                at,
                radius: a.radius,
                nodes: vec![first, first + 1],
            });
        }
    }
    for me in &mut b.v.meshes {
        me.prims.retain(|p| !p.idx.is_empty());
    }
    Ok(b.v)
}

/// Seats the body at the ride height `q` over the ground (meters): the body's levels of detail (and the dusk set's
/// headlamp pool drawn with them) move up by `q`; the wheels stay with their centers at the tread radius, so they sit
/// at `R - q` over the body's origin (GT3 draws the model's origin, the body's lowest
/// point, at the ride height over the ground; its showroom lifts the body by `q` so the tires touch the floor). The
/// contact shadow (node 6) stays on the ground.
pub fn seat(v: &mut View, q: f32) {
    for n in v.nodes.iter_mut().filter(|n| n.name.starts_with("lod")) {
        let [x, y, z] = n.at.unwrap_or([0.0; 3]);
        n.at = Some([x, y + q, z]);
    }
}

/// GT3's lamp records as the car's lights: kind 0 head, 1 tail, 2 brake, the position (words 12..14, meters, the
/// model frame).
pub fn lamps(l: &Lamps) -> Vec<(u8, [f32; 3])> {
    let mut out = Vec::new();
    for (kind, tab) in l.iter().enumerate() {
        for r in tab {
            let (Some(&x), Some(&y), Some(&z)) = (r.get(12), r.get(13), r.get(14)) else {
                continue;
            };
            let p = [x, y, z].map(f32::from_bits);
            if p.iter().all(|v| v.is_finite()) {
                out.push((kind as u8, p));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
