//! A course's objects as its drawing records: the course head (cells' bounds, every material, the meshes more than
//! one cell uses, the resident `far` and `sky` groups), its cells of [`CELL_M`] along the route and its texture set.
//!
//! Built: the objects listed by kind ([`KINDS`]), each one mesh of
//! one part per material key; a material made where a mesh first draws with it, a texture where a material first
//! uses it; vertex colors as bytes over 255;
//! a textured material's wrap per axis its texture's GS CLAMP mode ([`super::model::repeats`]). An instance goes to the cell of the route point nearest its bounds'
//! center; `collision` and `lod` objects are not drawn.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ovol::format::Error;
use ovol::models::records::course::{Cell, CellDrawFacts, CellInfo, Course, CourseLook, Group, MaterialLight};
use ovol::models::records::material::{Alpha, Blend, Material, Sampler, VertexColor, Wrap};
use ovol::models::records::mesh::{DrawRange, Mesh};
use ovol::models::records::model::{Instance, Placement, SHARED};
use ovol::models::records::texture::{BcFormat, Pixels, TexRef, TexSet, Texture};

use crate::draw::tags::gt3_tags;

use super::model::{adds, repeats};
use super::objects::{
    AlphaMark, CULL_MARK, KINDS, Object, ROAD_SURFACE, TexInfo, extras, parse_gs_tag, split_alpha_mark, users,
};
use super::physics::FloatSection;
use crate::draw::car::{colors, fold, indices, positions};

/// The drawing cells' length along the route (meters).
pub const CELL_M: f64 = 250.0;
/// The GS scale in a material's base color: the GS's 0x80 = 1.0 over vertex colors stored as bytes / 255.
pub const GS_SCALE: f32 = 255.0 / 128.0;

/// A loaded mesh: one part per material key.
struct LMesh {
    name: String,
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    /// Vertex normals: a lit packet's, zero elsewhere (empty: no lit packet).
    normals: Vec<[f32; 3]>,
    /// (first index, count, material).
    parts: Vec<(u32, u32, u32)>,
    /// Per triangle (vertex order), its draw order key ([`super::objects::draw_ranks`]).
    order: Vec<u64>,
    /// The triangle list once [`LMesh::layer`] regrouped it (None: the vertices in order).
    index: Option<Vec<u32>>,
    /// Per part, its draw layer over its material's (the course draw facts; empty: all 0).
    layers: Vec<i8>,
}

impl LMesh {
    /// Regroups each part's triangles by their rise (`rise`: per triangle, [`title_disc::layers::assign`]), a part per
    /// rise, and keeps each part's layer.
    fn layer(&mut self, rise: &[u8]) -> Result<(), Error> {
        let mut idx: Vec<u32> = (0..self.positions.len() as u32).collect();
        let parts: Vec<(u32, u32)> = self.parts.iter().map(|p| (p.0, p.1)).collect();
        let split = title_disc::layers::split(&parts, &mut idx, rise)
            .map_err(|e| Error(format!("{}: {e}", self.name)))?;
        self.parts = split.iter().map(|p| (p.first, p.count, self.parts[p.from].2)).collect();
        self.layers = split.iter().map(|p| p.layer).collect();
        if self.layers.iter().all(|&l| l == 0) {
            self.layers.clear();
        }
        self.index = Some(idx);
        Ok(())
    }

    fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        if self.positions.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for p in &self.positions {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        (mn, mx)
    }

    fn record(&self) -> Mesh {
        Mesh {
            name: self.name.clone(),
            positions: positions(self.positions.clone()),
            normals: (!self.normals.is_empty()).then(|| self.normals.clone()),
            uvs: Some(self.uvs.clone()),
            colors: Some(colors(self.colors.clone())),
            extra: Vec::new(),
            indices: indices(
                self.index
                    .clone()
                    .unwrap_or_else(|| (0..self.positions.len() as u32).collect()),
            ),
            ranges: self
                .parts
                .iter()
                .map(|&(first, count, material)| DrawRange {
                    first,
                    count,
                    material,
                    band: 0,
                })
                .collect(),
        }
    }
}

/// The scene as loaded: textures (by texture key), materials, meshes and, per mesh, its instance (name, extras,
/// kind).
struct Loaded {
    textures: Vec<String>,
    materials: Vec<Material>,
    /// Per material: how the course's light and fog reach it.
    light: Vec<MaterialLight>,
    meshes: Vec<LMesh>,
    instances: Vec<(String, String, &'static str)>,
    /// Per mesh, the model it came from (`course`, `light`, `far`, `sky`, `road`).
    models: Vec<&'static str>,
}

/// The material of key `key` (`texture`: its texture's place, for a textured key). A lit packet's mark (`@L..`) stays
/// on the name only; the chunk's own alpha rule (`~T..`, [`super::objects::alpha_mark`]) replaces the 0.5 cut and is named `#T..`;
/// a back-culled packet's mark (`!C`, last, [`CULL_MARK`]) makes it a single-sided copy named with `#C`.
fn material(full_key: &str, info: Option<&TexInfo>, texture: Option<u32>) -> Result<Material, Error> {
    let (full_key, culled) = match full_key.strip_suffix(CULL_MARK) {
        Some(k) => (k, true),
        None => (full_key, false),
    };
    let key = full_key;
    let (key, lit_mark) = match key.find('@') {
        Some(i) => key.split_at(i),
        None => (key, ""),
    };
    let (key, mark) = split_alpha_mark(key).map_err(Error)?;
    let (mut base, mut tex, mut sampler, mut alpha) = ([1.0f32; 4], None, Sampler::Nearest, Alpha::Opaque);
    let mut wrap = [Wrap::Clamp; 2];
    match (info, texture) {
        (Some(i), Some(t)) => {
            tex = Some(TexRef { texture: t, palette: 0 });
            sampler = Sampler::Smooth;
            // the texture's GS CLAMP register, per axis
            wrap = i.wrap.map(|m| if repeats(m) { Wrap::Repeat } else { Wrap::Clamp });
            if i.cut || i.blend {
                alpha = Alpha::Clip { cutoff: 0.5 };
            }
        }
        _ => {
            base = if key == ROAD_SURFACE {
                [0.9, 0.2, 0.9, 1.0]
            } else {
                [0.8, 0.8, 0.8, 1.0]
            };
        }
    }
    let mut depth_write = None;
    if key != ROAD_SURFACE {
        base = [GS_SCALE, GS_SCALE, GS_SCALE, 1.0];
        if let Some((blends, a, zwrite)) = parse_gs_tag(key) {
            if blends {
                alpha = Alpha::Blend {
                    mode: if adds(a) { Blend::Add } else { Blend::Alpha },
                    stp: false,
                };
            }
            if zwrite == blends {
                depth_write = Some(zwrite);
            }
        }
    }
    if let Some(m) = mark {
        match m {
            AlphaMark::Off => alpha = Alpha::Opaque,
            AlphaMark::Cut(cutoff) => alpha = Alpha::Clip { cutoff },
            AlphaMark::Blended { .. } => {
                alpha = Alpha::Blend {
                    mode: Blend::Alpha,
                    stp: false,
                };
                depth_write = Some(false);
            }
        }
    }
    let (mut name, gs) = match gt3_tags(key) {
        Some(t) => (t.base, t.gs),
        None => (key.to_string(), None),
    };
    if let Some(i) = full_key.find("~T") {
        let end = full_key.find('@').unwrap_or(full_key.len());
        name.push('#');
        name.push_str(&full_key[i + 1..end]);
    }
    name.push_str(lit_mark);
    // drawn with its back faces culled (GT3PLATES): a single-sided copy
    if culled {
        name.push_str("#C");
    }
    Ok(Material {
        name,
        base_color: base,
        texture: tex,
        variants: Vec::new(),
        paint_slot: None,
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler,
        wrap,
        alpha,
        vertex_color: VertexColor::Modulate,
        double_sided: !culled,
        depth_write,
        reflection: None,
        emissive: None,
        alt: None,
        light: None,
        draw_layer: 0,
        layer_kind: None,
        ps1_sort: None,
        course: None,
        gs,
        self_lit: false,
        when_braking: None,
    })
}

/// The texture key of a material key (`gt3:s0:t001#Gz` -> `s0:t001`, `gt3:s0:t001@L3` -> `s0:t001`,
/// `gt3:s0:t001~Toff` -> `s0:t001`, `gt3:s0:t001!C` -> `s0:t001`).
fn texture_key(key: &str) -> &str {
    let tk = key.strip_prefix("gt3:").unwrap_or(key);
    let tk = tk.strip_suffix(CULL_MARK).unwrap_or(tk);
    let tk = tk.split('@').next().unwrap_or(tk);
    tk.split(['#', '~']).next().unwrap_or(tk)
}

fn load(objs: &[Object], infos: &BTreeMap<String, TexInfo>) -> Result<Loaded, Error> {
    let users = users(objs);
    let mut l = Loaded {
        textures: Vec::new(),
        materials: Vec::new(),
        light: Vec::new(),
        meshes: Vec::new(),
        instances: Vec::new(),
        models: Vec::new(),
    };
    let mut mat_of: HashMap<&str, u32> = HashMap::new();
    let mut tex_of: HashMap<&str, u32> = HashMap::new();
    for kind in KINDS {
        for o in objs.iter().filter(|o| o.kind == kind) {
            let mut m = LMesh {
                name: o.name.clone(),
                positions: Vec::new(),
                uvs: Vec::new(),
                colors: Vec::new(),
                normals: Vec::new(),
                parts: Vec::new(),
                order: Vec::new(),
                index: None,
                layers: Vec::new(),
            };
            for (key, tris) in &o.prims {
                let mi = match mat_of.get(key.as_str()) {
                    Some(&i) => i,
                    None => {
                        let tk = texture_key(key);
                        let info = infos.get(tk);
                        let t = info.map(|_| {
                            *tex_of.entry(tk).or_insert_with(|| {
                                l.textures.push(tk.to_string());
                                l.textures.len() as u32 - 1
                            })
                        });
                        l.materials.push(material(key, info, t)?);
                        l.light.push(match o.lit.get(key) {
                            Some((_, terms)) => MaterialLight::Lit(*terms),
                            // GT3 draws the sky with fog off and the backdrop at a hundredth of its distance
                            None if matches!(o.kind, "sky" | "far") => MaterialLight::Sky,
                            None => MaterialLight::Prelit,
                        });
                        let i = l.materials.len() as u32 - 1;
                        mat_of.insert(key, i);
                        i
                    }
                };
                let first = m.positions.len() as u32;
                let lit_normals = o.lit.get(key).map(|x| &x.0);
                if lit_normals.is_some() && m.normals.len() < m.positions.len() {
                    m.normals.resize(m.positions.len(), [0.0; 3]);
                }
                for (ti, t) in tris.iter().enumerate() {
                    if let Some(ns) = lit_normals {
                        m.normals.extend(ns.get(ti).copied().unwrap_or([[0.0; 3]; 3]));
                    } else if !m.normals.is_empty() {
                        m.normals.extend([[0.0; 3]; 3]);
                    }
                    for c in t {
                        m.positions.push(c.0);
                        m.uvs.push(c.1);
                        m.colors.push(c.2.map(|x| f32::from((x * 255.0).round() as u8) / 255.0));
                    }
                }
                // (only the course model's faces are ordered; the road pieces and the other models carry none)
                let keys = o.order.get(key).map_or(&[][..], Vec::as_slice);
                if keys.is_empty() && o.model != "course" {
                    m.order.extend(std::iter::repeat_n(0, tris.len()));
                } else if keys.len() != tris.len() {
                    return Err(Error(format!(
                        "{}: {key}: {} order keys for {} triangles",
                        o.name,
                        keys.len(),
                        tris.len()
                    )));
                } else {
                    m.order.extend_from_slice(keys);
                }
                m.parts.push((first, m.positions.len() as u32 - first, mi));
            }
            l.meshes.push(m);
            l.models.push(o.model);
            l.instances.push((o.name.clone(), extras(o, infos, &users), o.kind));
        }
    }
    Ok(l)
}

/// A placed mesh: at the origin, unscaled.
fn instance(name: &str, extras: &str, mesh: u32, placement: Placement) -> Instance {
    Instance {
        name: name.to_string(),
        mesh,
        origin: [0.0; 3],
        linear: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        variant: 0,
        tint: [1.0; 4],
        flags: 0,
        layer: 0,
        placement,
        lod: None,
        extras: extras.to_string(),
    }
}

/// A course's drawing records.
pub struct Drawn {
    pub course: Course,
    pub tex: TexSet,
    pub cells: Vec<Cell>,
    /// What the course order did ([`course_order`]).
    pub order_note: String,
}

/// A texture's picture: width, height, RGBA.
pub type Picture = (u32, u32, Vec<u8>);

/// `rgba` (`width` x `height`, checked) in BC blocks: padded to 4 x 4
/// blocks with the edge texels repeated.
fn bc_encode(width: u32, height: u32, rgba: &[u8], format: BcFormat) -> Vec<u8> {
    use block_compression::{BC7Settings, CompressionVariant};
    let (pw, ph) = (width.div_ceil(4) * 4, height.div_ceil(4) * 4);
    let mut pad = vec![0u8; (pw * ph * 4) as usize];
    for y in 0..ph {
        let sy = y.min(height - 1);
        for x in 0..pw {
            let sx = x.min(width - 1);
            let s = ((sy * width + sx) * 4) as usize;
            let d = ((y * pw + x) * 4) as usize;
            pad[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    let v = match format {
        BcFormat::Bc1 => CompressionVariant::BC1,
        BcFormat::Bc4 => CompressionVariant::BC4,
        BcFormat::Bc7 => CompressionVariant::BC7(BC7Settings::alpha_fast()),
    };
    let mut out = vec![0u8; v.blocks_byte_size(pw, ph)];
    block_compression::encode::compress_rgba8(v, &pad, &mut out, pw, ph, pw * 4);
    out
}

/// A texture: an index image with one palette when it has at most 256 colors, else BC4 when it
/// is gray and opaque, else BC7.
fn texture(name: String, pic: &Picture) -> Result<Texture, Error> {
    let (w, h, rgba) = (pic.0, pic.1, &pic.2);
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return Err(Error(format!(
            "{name}: picture of {} bytes is not {w} x {h}",
            rgba.len()
        )));
    }
    let px = |_: usize, x: u32, y: u32| -> [u8; 4] {
        let o = ((y * w + x) * 4) as usize;
        rgba.get(o..o + 4).map_or([0; 4], |b| [b[0], b[1], b[2], b[3]])
    };
    let pixels = match fold(w, h, 1, px) {
        Some(p) => p,
        None => {
            let gray = rgba
                .chunks_exact(4)
                .all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255);
            let format = if gray { BcFormat::Bc4 } else { BcFormat::Bc7 };
            Pixels::Bc {
                format,
                blocks: bc_encode(w, h, rgba, format),
            }
        }
    };
    Ok(Texture {
        name,
        width: w,
        height: h,
        mips: true,
        pixels,
    })
}

/// The course head, texture set and cells of course `id` from its objects. `pictures(key)`: a texture's size and
/// RGBA; `sections`, `length_m`: the route.
pub fn build(
    id: &str,
    objs: &[Object],
    infos: &BTreeMap<String, TexInfo>,
    pictures: &dyn Fn(&str) -> Option<Picture>,
    sections: &[FloatSection],
    length_m: f64,
) -> Result<Drawn, Error> {
    let l = load(objs, infos)?;
    let mut textures = Vec::with_capacity(l.textures.len());
    for (t, key) in l.textures.iter().enumerate() {
        let pic = pictures(key).ok_or_else(|| Error(format!("texture {key}: no picture")))?;
        textures.push(texture(format!("texture {t}"), &pic)?);
    }
    let ncells = ((length_m / CELL_M).ceil() as usize).max(1);
    let cell_of = |p: [f64; 3]| -> usize {
        let d2 = |q: &[f32; 3]| (f64::from(q[0]) - p[0]).powi(2) + (f64::from(q[2]) - p[2]).powi(2);
        let dist = sections
            .iter()
            .min_by(|a, b| d2(&a.point).total_cmp(&d2(&b.point)))
            .map_or(0.0, |s| s.dist_m);
        ((dist.rem_euclid(length_m.max(1.0)) / CELL_M) as usize).min(ncells - 1)
    };
    // an instance at the origin, unscaled: its world box is its mesh's
    let world_box = |m: &LMesh| -> ([f32; 3], [f32; 3]) {
        let (mn, mx) = m.bounds();
        let mut b = ([f32::MAX; 3], [f32::MIN; 3]);
        for corner in 0..8 {
            let p = [
                if corner & 1 == 0 { mn[0] } else { mx[0] },
                if corner & 2 == 0 { mn[1] } else { mx[1] },
                if corner & 4 == 0 { mn[2] } else { mx[2] },
            ];
            for a in 0..3 {
                let e = |c: usize| if c == a { 1.0f32 } else { 0.0 };
                let w = 0.0f32 + e(0) * p[0] + e(1) * p[1] + e(2) * p[2];
                b.0[a] = b.0[a].min(w);
                b.1[a] = b.1[a].max(w);
            }
        }
        b
    };
    let mut cell_inst: Vec<(usize, usize)> = Vec::new();
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, (_, _, kind)) in l.instances.iter().enumerate() {
        if l.meshes[i].positions.is_empty() {
            continue;
        }
        match *kind {
            "collision" | "lod" => {}
            "sky" => groups.entry("sky").or_default().push(i),
            "far" => groups.entry("far").or_default().push(i),
            _ => {
                let b = world_box(&l.meshes[i]);
                let center = std::array::from_fn(|a| (f64::from(b.0[a]) + f64::from(b.1[a])) / 2.0);
                cell_inst.push((i, cell_of(center)));
            }
        }
    }
    // Course draw facts: the course model's faces in the cells layered by GT3's draw order
    let mut l = l;
    let order_note = course_order(&mut l, &cell_inst)?;
    // every instance draws its own mesh: a mesh is shared only when one instance is in two cells (never)
    let mut mesh_cells: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for &(i, cell) in &cell_inst {
        mesh_cells.entry(i).or_default().insert(cell);
    }
    let mut shared = Vec::new();
    let mut shared_id: BTreeMap<usize, u32> = BTreeMap::new();
    for (&m, cells) in &mesh_cells {
        if cells.len() > 1 {
            shared_id.insert(m, shared.len() as u32);
            shared.push(l.meshes[m].record());
        }
    }
    let mut cells: Vec<Cell> = (0..ncells)
        .map(|k| Cell {
            index: k as u32,
            meshes: Vec::new(),
            instances: Vec::new(),
            draw: None,
        })
        .collect();
    let mut infos_out: Vec<CellInfo> = (0..ncells)
        .map(|k| CellInfo {
            from_m: (k as f64 * CELL_M) as f32,
            to_m: ((k + 1) as f64 * CELL_M).min(length_m) as f32,
            bounds: ([f32::MAX; 3], [f32::MIN; 3]),
            triangles: 0,
        })
        .collect();
    for &(i, cell) in &cell_inst {
        let mid = match shared_id.get(&i) {
            Some(&s) => s | SHARED,
            None => {
                cells[cell].meshes.push(l.meshes[i].record());
                let layers = l.meshes[i].layers.clone();
                if !layers.is_empty() {
                    let n = cells[cell].meshes.len();
                    let d = cells[cell].draw.get_or_insert_with(CellDrawFacts::default);
                    d.meshes.resize(n - 1, Vec::new());
                    d.meshes.push(layers);
                }
                cells[cell].meshes.len() as u32 - 1
            }
        };
        let (name, ex, _) = &l.instances[i];
        cells[cell].instances.push(instance(name, ex, mid, Placement::World));
        let b = world_box(&l.meshes[i]);
        let info = &mut infos_out[cell];
        info.triangles += (l.meshes[i].positions.len() / 3) as u32;
        for a in 0..3 {
            info.bounds.0[a] = info.bounds.0[a].min(b.0[a]);
            info.bounds.1[a] = info.bounds.1[a].max(b.1[a]);
        }
    }
    let resident = groups
        .into_iter()
        .map(|(name, inst)| {
            let placement = if name == "sky" {
                Placement::CameraCentred
            } else {
                Placement::World
            };
            let meshes = inst.iter().map(|&i| l.meshes[i].record()).collect();
            let instances = inst
                .iter()
                .enumerate()
                .map(|(k, &i)| instance(&l.instances[i].0, &l.instances[i].1, k as u32, placement))
                .collect();
            Group {
                name: name.to_string(),
                meshes,
                instances,
            }
        })
        .collect();
    let course = Course {
        id: id.to_string(),
        names: Vec::new(),
        length_m: (length_m != 0.0).then_some(length_m),
        cells: infos_out,
        materials: l.materials,
        shared,
        resident,
        lods: Vec::new(),
        scene: None,
        lighting: None,
        exposure: None,
        time: None,
        look: Some(CourseLook {
            materials: l.light,
            ..CourseLook::default()
        }),
        resident_draw: Vec::new(),
        sky_light: None,
    };
    Ok(Drawn {
        course,
        tex: TexSet { textures },
        cells,
        order_note,
    })
}

/// GT3's coplanar rule on the course model's faces in the cells (the course draw facts, [`title_disc::layers`]): GT3
/// draws slot 1 node by node, each program's meshes in order, each mesh packet by packet, under a depth test that
/// passes equal depth, so of two faces on one plane the later drawn shows. Every placed course-model mesh's faces with
/// their order keys (the mesh's draw rank << 32, the packet << 16, the triangle) take part; each mesh's parts are
/// regrouped by their faces' rise ([`LMesh::layer`]). Returns the note.
fn course_order(l: &mut Loaded, cell_inst: &[(usize, usize)]) -> Result<String, Error> {
    use title_disc::layers::{Face, assign};
    let mut faces = Vec::new();
    let mut owner: Vec<(usize, usize)> = Vec::new();
    for &(i, _) in cell_inst {
        if l.models[i] != "course" {
            continue;
        }
        let m = &l.meshes[i];
        for &(first, count, mat) in &m.parts {
            let base = l.materials.get(mat as usize).map_or(0, |x| x.draw_layer);
            for t in (first / 3)..((first + count) / 3) {
                let v = 3 * t as usize;
                faces.push(Face {
                    corners: std::array::from_fn(|k| m.positions[v + k].map(f64::from)),
                    order: m.order[t as usize],
                    material: mat,
                    base,
                    uv: std::array::from_fn(|k| m.uvs[v + k]),
                    color: std::array::from_fn(|k| m.colors[v + k]),
                });
                owner.push((i, t as usize));
            }
        }
    }
    let a = assign(&faces);
    let mut rise: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    for (k, &(i, t)) in owner.iter().enumerate() {
        if a.rise[k] > 0 {
            rise.entry(i)
                .or_insert_with(|| vec![0; l.meshes[i].positions.len() / 3])[t] = a.rise[k];
        }
    }
    for (i, r) in &rise {
        l.meshes[*i].layer(r)?;
    }
    Ok(format!(
        "course order: {} faces, {} pairs ({} ties, {} of one picture left), {} faces raised in {} meshes, {} capped",
        faces.len(),
        a.pairs,
        a.ties,
        a.same_look,
        a.raised(),
        rise.len(),
        a.capped
    ))
}
