//! One course walked: every drawn triangle of its cells and resident groups, placed in the world, measured, and
//! counted against the material region it draws with (a "use"). Nothing here classifies; it only gathers what the
//! content says (surface under the triangle, the layer it sits on, its placement) and plain geometry.

use std::collections::BTreeMap;

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::Record;
use ovol::models::records::course::{Cell, Course, Ground, Physics};
use ovol::models::records::material::{Alpha, Material};
use ovol::models::records::mesh::{Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, SHARED};
use ovol::models::records::texture::TexSet;

use crate::Res;
use crate::road::RoadGrid;

/// Where a use sits, as the content says it: a resident group's name, a scene kind (GT3 `gt3_kind`, GT4
/// `scene_kind`), or the cell (the course's streamed drawing).
pub fn layer_of(group: Option<&str>, inst: &Instance) -> String {
    if let Some(g) = group {
        return format!("group:{g}");
    }
    for key in ["\"gt3_kind\":\"", "\"scene_kind\":\""] {
        if let Some(p) = inst.extras.find(key) {
            let rest = &inst.extras[p + key.len()..];
            if let Some(e) = rest.find('"') {
                return format!("kind:{}", &rest[..e]);
            }
        }
    }
    // GT1 / GT2 cells: route sections (the track) and trackside models
    if inst.name.starts_with("section ") {
        return "cell:section".into();
    }
    if inst.name.starts_with("group ") || inst.name.starts_with("model ") {
        return "cell:model".into();
    }
    "cell".into()
}

/// The key of a use within a course: material index and, for PS1 page textures, the UV island (texels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UseKey {
    pub material: u32,
    pub island: u32,
}

/// What one material region gathered in one course.
#[derive(Clone, Debug, Default)]
pub struct Use {
    pub tris: u64,
    pub area: f64,
    /// Flat area (|normal y| > 0.7).
    pub up: f64,
    /// Vertical area (|normal y| < 0.3).
    pub vertical: f64,
    /// Sloped area (the rest).
    pub sloped: f64,
    /// Upward area lying on the physics road, by ground (None: a code with no known meaning).
    pub on_road: BTreeMap<String, f64>,
    /// Upward area on the road by the title's raw surface code.
    pub codes: BTreeMap<u8, f64>,
    /// Vertical area by height band above the nearest road: low (top <= 4 m), panel (bottom >= 2 m, <= 6 m tall),
    /// tall (top > 4 m), far (no road within 12 m).
    pub bands: BTreeMap<&'static str, f64>,
    /// Area by layer (`layer_of`).
    pub layers: BTreeMap<String, f64>,
    /// Instances by placement (`World`, `SpriteYaw`, ...).
    pub placements: BTreeMap<String, u64>,
    /// Area-weighted sum of meters per texel, and the weight.
    pub mpt: (f64, f64),
    /// The UV rectangle in texels [u0, v0, u1, v1] (the island's, or the whole texture's).
    pub rect: [f64; 4],
}

impl Use {
    fn grow(&mut self, r: [f64; 4]) {
        if self.tris == 0 {
            self.rect = r;
        } else {
            self.rect = [
                self.rect[0].min(r[0]),
                self.rect[1].min(r[1]),
                self.rect[2].max(r[2]),
                self.rect[3].max(r[3]),
            ];
        }
    }
}

/// A course read for the walk.
pub struct Loaded {
    pub course: Course,
    pub texset: Option<TexSet>,
    pub cells: Vec<Cell>,
    pub physics: Option<Physics>,
}

fn read<T: Record>(o: &Ovol, id: &str, kind: Kind, sub: u32) -> Res<Option<T>> {
    let key = Key {
        id: id.into(),
        kind: kind.tag(),
        sub,
    };
    match o.read_record::<T>(&key) {
        None => Ok(None),
        Some(r) => r.map(Some).map_err(|e| format!("{id} {kind:?} {sub}: {e}")),
    }
}

pub fn load(o: &Ovol, id: &str) -> Res<Loaded> {
    let course: Course = read(o, id, Kind::Course, 0)?.ok_or_else(|| format!("{id}: no Course record"))?;
    let texset = read(o, id, Kind::TexSet, 0)?;
    let physics = read(o, id, Kind::Physics, 0)?;
    let mut cells = Vec::new();
    for sub in 0..course.cells.len() as u32 {
        if let Some(c) = read::<Cell>(o, id, Kind::Cell, sub)? {
            cells.push(c);
        }
    }
    Ok(Loaded {
        course,
        texset,
        cells,
        physics,
    })
}

fn positions(m: &Mesh) -> Vec<[f64; 3]> {
    match &m.positions {
        Positions::F32(v) => v.iter().map(|p| p.map(f64::from)).collect(),
        Positions::Q16 { offset, scale, data } => data
            .iter()
            .map(|q| {
                [
                    f64::from(offset[0]) + f64::from(scale[0]) * f64::from(q[0]),
                    f64::from(offset[1]) + f64::from(scale[1]) * f64::from(q[1]),
                    f64::from(offset[2]) + f64::from(scale[2]) * f64::from(q[2]),
                ]
            })
            .collect(),
    }
}

fn index(m: &Mesh, i: usize) -> Option<usize> {
    match &m.indices {
        Indices::U16(v) => v.get(i).map(|&x| x as usize),
        Indices::U32(v) => v.get(i).map(|&x| x as usize),
    }
}

fn place(inst: &Instance, p: [f64; 3]) -> [f64; 3] {
    let l = &inst.linear;
    let mut out = inst.origin;
    for (r, o) in out.iter_mut().enumerate() {
        *o += f64::from(l[0][r]) * p[0] + f64::from(l[1][r]) * p[1] + f64::from(l[2][r]) * p[2];
    }
    out
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// The texture size of a material (texels), if textured.
pub fn tex_size(mat: &Material, ts: Option<&TexSet>) -> Option<(u32, u32)> {
    let t = mat.texture.as_ref()?;
    let tx = ts?.textures.get(t.texture as usize)?;
    Some((tx.width, tx.height))
}

/// UV islands of PS1 page textures: rectangles (texels) that overlap merge, so each island is one image packed in
/// the page (as a TIM was). Rectangles are shrunk by half a texel first, so images that only touch stay apart.
#[derive(Default)]
pub struct Islands {
    pub rects: Vec<[f64; 4]>,
}

impl Islands {
    fn overlaps(a: &[f64; 4], b: &[f64; 4]) -> bool {
        a[0] + 0.5 < b[2] && b[0] + 0.5 < a[2] && a[1] + 0.5 < b[3] && b[1] + 0.5 < a[3]
    }

    /// Adds a rectangle, merging every island it overlaps.
    pub fn add(&mut self, mut r: [f64; 4]) {
        loop {
            let hit = self.rects.iter().position(|x| Self::overlaps(x, &r));
            match hit {
                Some(i) => {
                    let x = self.rects.swap_remove(i);
                    r = [x[0].min(r[0]), x[1].min(r[1]), x[2].max(r[2]), x[3].max(r[3])];
                }
                None => break,
            }
        }
        self.rects.push(r);
    }

    pub fn find(&self, r: &[f64; 4]) -> u32 {
        let c = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        self.rects
            .iter()
            .position(|x| c[0] >= x[0] && c[0] <= x[2] && c[1] >= x[1] && c[1] <= x[3])
            .unwrap_or(0) as u32
    }
}

/// One drawn triangle, placed.
struct Tri {
    material: u32,
    p: [[f64; 3]; 3],
    uv: Option<[[f64; 2]; 3]>,
    layer: usize,
}

/// Every drawn triangle of the course: cells and resident groups, instances placed.
fn triangles(l: &Loaded, layers: &mut Vec<String>, placements: &mut BTreeMap<(u32, String), u64>) -> Vec<Tri> {
    let mut out = Vec::new();
    let layer_ix = |s: String, layers: &mut Vec<String>| -> usize {
        match layers.iter().position(|x| *x == s) {
            Some(i) => i,
            None => {
                layers.push(s);
                layers.len() - 1
            }
        }
    };
    let mut walk = |meshes: &[Mesh], insts: &[Instance], group: Option<&str>, out: &mut Vec<Tri>| {
        for inst in insts {
            let mesh = if inst.mesh & SHARED != 0 {
                l.course.shared.get((inst.mesh & !SHARED) as usize)
            } else {
                meshes.get(inst.mesh as usize)
            };
            let Some(mesh) = mesh else { continue };
            let layer = layer_ix(layer_of(group, inst), layers);
            let pos = positions(mesh);
            let world: Vec<[f64; 3]> = pos.iter().map(|&p| place(inst, p)).collect();
            for r in &mesh.ranges {
                *placements
                    .entry((r.material, format!("{:?}", inst.placement)))
                    .or_default() += 1;
                let mut k = r.first as usize;
                let end = (r.first + r.count) as usize;
                while k + 3 <= end {
                    let ix = [index(mesh, k), index(mesh, k + 1), index(mesh, k + 2)];
                    k += 3;
                    let [Some(a), Some(b), Some(c)] = ix else { continue };
                    let (Some(&pa), Some(&pb), Some(&pc)) = (world.get(a), world.get(b), world.get(c)) else {
                        continue;
                    };
                    let uv = mesh.uvs.as_ref().and_then(|u| {
                        let (ua, ub, uc) = (u.get(a)?, u.get(b)?, u.get(c)?);
                        Some([ua, ub, uc].map(|x| [f64::from(x[0]), f64::from(x[1])]))
                    });
                    out.push(Tri {
                        material: r.material,
                        p: [pa, pb, pc],
                        uv,
                        layer,
                    });
                }
            }
        }
    };
    for g in &l.course.resident {
        walk(&g.meshes, &g.instances, Some(g.name.as_str()), &mut out);
    }
    for c in &l.cells {
        walk(&c.meshes, &c.instances, None, &mut out);
    }
    out
}

/// The walk's result for one course.
pub struct Walked {
    pub uses: BTreeMap<UseKey, Use>,
    /// Triangles whose center was tested against the road, and the share that found it (a frame check).
    pub road_tested: u64,
    pub road_hit: u64,
}

/// Walks one course. `page_islands`: split GT2's VRAM page textures into UV islands (one per packed image).
pub fn walk(l: &Loaded, page_islands: bool, ground_of: &dyn Fn(u8) -> Option<Ground>) -> Walked {
    let mut layers = Vec::new();
    let mut placements = BTreeMap::new();
    let tris = triangles(l, &mut layers, &mut placements);
    let grid = l.physics.as_ref().map(RoadGrid::new);
    let ts = l.texset.as_ref();
    // texel rectangles per triangle, and islands per material
    let mut islands: BTreeMap<u32, Islands> = BTreeMap::new();
    let rect_of = |t: &Tri| -> Option<[f64; 4]> {
        let mat = l.course.materials.get(t.material as usize)?;
        let (w, h) = tex_size(mat, ts)?;
        let uv = t.uv?;
        let us = uv.map(|x| x[0] * f64::from(w));
        let vs = uv.map(|x| x[1] * f64::from(h));
        Some([
            us.iter().copied().fold(f64::MAX, f64::min),
            vs.iter().copied().fold(f64::MAX, f64::min),
            us.iter().copied().fold(f64::MIN, f64::max),
            vs.iter().copied().fold(f64::MIN, f64::max),
        ])
    };
    // only GT2's VRAM page textures (materials named `tpage .. clut ..`) hold many images
    let is_page = |m: u32| {
        page_islands
            && l.course
                .materials
                .get(m as usize)
                .is_some_and(|x| x.name.starts_with("tpage "))
    };
    if page_islands {
        for t in tris.iter().filter(|t| is_page(t.material)) {
            if let Some(r) = rect_of(t) {
                islands.entry(t.material).or_default().add(r);
            }
        }
    }
    let mut uses: BTreeMap<UseKey, Use> = BTreeMap::new();
    let (mut tested, mut hit) = (0u64, 0u64);
    for t in &tris {
        let r = rect_of(t);
        let island = match (is_page(t.material), r, islands.get(&t.material)) {
            (true, Some(r), Some(is)) => is.find(&r),
            _ => 0,
        };
        let u = uses
            .entry(UseKey {
                material: t.material,
                island,
            })
            .or_default();
        let n = cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
        let a2 = len(n);
        let area = a2 / 2.0;
        if let Some(r) = r {
            u.grow(r);
            // meters per texel from the triangle's area against its UV area (half the bounding box, as for the
            // world side: a triangle covers half its parallelogram)
            if let Some(uv) = t.uv {
                let mat = l.course.materials.get(t.material as usize);
                if let Some((w, h)) = mat.and_then(|m| tex_size(m, ts)) {
                    let du = [
                        (uv[1][0] - uv[0][0]) * f64::from(w),
                        (uv[1][1] - uv[0][1]) * f64::from(h),
                    ];
                    let dv = [
                        (uv[2][0] - uv[0][0]) * f64::from(w),
                        (uv[2][1] - uv[0][1]) * f64::from(h),
                    ];
                    let ta = (du[0] * dv[1] - du[1] * dv[0]).abs() / 2.0;
                    if ta > 1e-6 && area > 1e-6 {
                        u.mpt.0 += (area / ta).sqrt() * area;
                        u.mpt.1 += area;
                    }
                }
            }
        }
        u.tris += 1;
        u.area += area;
        *u.layers.entry(layers[t.layer].clone()).or_default() += area;
        if a2 <= 1e-9 {
            continue;
        }
        let ny = n[1] / a2;
        let c = [
            (t.p[0][0] + t.p[1][0] + t.p[2][0]) / 3.0,
            (t.p[0][1] + t.p[1][1] + t.p[2][1]) / 3.0,
            (t.p[0][2] + t.p[1][2] + t.p[2][2]) / 3.0,
        ];
        if ny.abs() > 0.7 {
            // flat: up or down alike (PS1 faces are wound either way, and many are double-sided)
            u.up += area;
            if let Some(g) = &grid {
                tested += 1;
                if let Some(code) = g.surface_at(c[0], c[1], c[2], 0.5) {
                    hit += 1;
                    *u.codes.entry(code).or_default() += area;
                    let name = ground_of(code).map_or("unknown".to_string(), |g| format!("{g:?}"));
                    *u.on_road.entry(name).or_default() += area;
                }
            }
        } else if ny.abs() < 0.3 {
            u.vertical += area;
            let (lo, hi) = (
                t.p.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
                t.p.iter().map(|p| p[1]).fold(f64::MIN, f64::max),
            );
            let band = match grid.as_ref().and_then(|g| g.road_y_near(c[0], c[2], lo)) {
                None => "far",
                Some(ry) => {
                    let (b, top) = (lo - ry, hi - ry);
                    if b >= 2.0 && hi - lo <= 6.0 {
                        "panel"
                    } else if top <= 4.0 {
                        "low"
                    } else {
                        "tall"
                    }
                }
            };
            *u.bands.entry(band).or_default() += area;
        } else {
            // sloped faces (banks, roofs, embankments)
            u.sloped += area;
        }
    }
    for ((m, p), n) in placements {
        // placements are per material, shared by its islands
        for (k, u) in uses.iter_mut() {
            if k.material == m {
                *u.placements.entry(p.clone()).or_default() += n;
            }
        }
    }
    // a texture that is one image: the use covers all of it
    for (k, u) in uses.iter_mut() {
        if !is_page(k.material)
            && let Some((w, h)) = l
                .course
                .materials
                .get(k.material as usize)
                .and_then(|m| tex_size(m, ts))
        {
            u.rect = [0.0, 0.0, f64::from(w), f64::from(h)];
        }
    }
    Walked {
        uses,
        road_tested: tested,
        road_hit: hit,
    }
}

/// The alpha mode of a material, as text.
pub fn alpha_text(m: &Material) -> &'static str {
    match m.alpha {
        Alpha::Opaque => "opaque",
        Alpha::Clip { .. } => "clip",
        Alpha::Blend { .. } => "blend",
    }
}
