//! A view's parts as the renderer's scene holds them: textures in the order a material first uses them, a material
//! per (view material, paint textures) where a mesh first draws with it, one mesh per view mesh, the placed meshes
//! in node order. This is the order legacy's glTF loader gave (gt2r-scene `gltf.rs`), which the converted OVol
//! keeps; the records' texture and material numbers follow it.

use std::collections::HashMap;

use ovol::models::records::material::{Alpha, LayerKind, Ps1Sort};

use super::view::{Image, VMat, View};

/// A scene material (references are scene texture numbers).
#[derive(Clone, Debug)]
pub struct SMat {
    pub name: String,
    pub texture: Option<usize>,
    pub variants: Vec<usize>,
    pub smooth: bool,
    pub alpha: Alpha,
    pub double_sided: bool,
    pub reflection: Option<(usize, f32)>,
    pub alt: Option<(usize, Vec<usize>)>,
    pub light: Option<SLight>,
    pub draw_layer: i8,
    pub layer_kind: Option<LayerKind>,
    pub ps1_sort: Option<Ps1Sort>,
}

/// A material's light masks.
#[derive(Clone, Debug)]
pub struct SLight {
    pub texture: usize,
    pub variants: Vec<usize>,
    pub alt: Option<usize>,
    pub alt_variants: Vec<usize>,
}

/// A scene mesh: the primitives' vertices one after the other, a part per primitive.
#[derive(Clone, Debug, Default)]
pub struct SMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub colors: Option<Vec<[f32; 4]>>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub normals: Option<Vec<[f32; 3]>>,
    pub indices: Vec<u32>,
    /// (first index, index count, material).
    pub parts: Vec<(u32, u32, usize)>,
}

/// A placed mesh.
#[derive(Clone, Debug)]
pub struct SInst {
    pub mesh: usize,
    pub node: usize,
}

/// One view as a scene.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub textures: Vec<Image>,
    pub materials: Vec<SMat>,
    pub meshes: Vec<SMesh>,
    pub instances: Vec<SInst>,
}

struct Loader<'a> {
    v: &'a View,
    out: Scene,
    images: HashMap<usize, usize>,
    materials: HashMap<MatKey, usize>,
    meshes: HashMap<usize, Option<usize>>,
}

type MatKey = (usize, Vec<Option<usize>>, Vec<Option<usize>>, Vec<[Option<usize>; 2]>);

impl Loader<'_> {
    fn texture(&mut self, image: usize) -> usize {
        if let Some(&t) = self.images.get(&image) {
            return t;
        }
        self.out.textures.push(self.v.images[image].clone());
        let t = self.out.textures.len() - 1;
        self.images.insert(image, t);
        t
    }

    fn base(&mut self, m: usize) -> Option<usize> {
        self.v.materials[m].image.map(|i| self.texture(i))
    }

    fn alt(&mut self, m: usize) -> Option<usize> {
        self.v.materials[m].psx.alt.map(|i| self.texture(i))
    }

    fn masks(&mut self, m: usize) -> Option<[Option<usize>; 2]> {
        let l = self.v.materials[m].psx.light?;
        let a = self.texture(l.0);
        let b = l.1.map(|i| self.texture(i));
        Some([Some(a), b])
    }

    fn material(
        &mut self,
        mi: usize,
        variants: Vec<Option<usize>>,
        alts: Vec<Option<usize>>,
        masks: Vec<[Option<usize>; 2]>,
    ) -> usize {
        let key = (mi, variants.clone(), alts.clone(), masks.clone());
        if let Some(&id) = self.materials.get(&key) {
            return id;
        }
        let vm: &VMat = &self.v.materials[mi];
        let (texture, smooth) = match vm.image {
            Some(i) => (Some(self.texture(i)), self.v.images[i].smooth),
            None => (None, false),
        };
        let reflection = vm
            .psx
            .reflection
            .map(|i| (self.texture(i), super::view::REFLECTION_STRENGTH));
        let mut m = SMat {
            name: vm.name.clone(),
            texture,
            variants: Vec::new(),
            smooth,
            alpha: super::view::alpha(vm),
            // PS1-sorted faces with no culling are two-sided; a culled rule (GT2's garage treads)
            // keeps its one side
            double_sided: match &vm.psx.faces {
                Some(f) => !f.cull || vm.double_sided,
                None => vm.double_sided,
            },
            reflection,
            alt: None,
            light: None,
            draw_layer: vm.psx.draw_layer.unwrap_or(0),
            layer_kind: vm.psx.layer_kind,
            ps1_sort: vm.psx.faces,
        };
        m.variants = variants.iter().filter_map(|v| v.or(texture)).collect();
        if m.variants.len() != variants.len() {
            m.variants.clear();
        }
        if let Some(t) = self.alt(mi) {
            let mut v: Vec<usize> = alts.iter().filter_map(|a| a.or(Some(t))).collect();
            if v.len() != alts.len() {
                v.clear();
            }
            m.alt = Some((t, v));
        }
        if let Some([Some(mk), am]) = self.masks(mi) {
            let variants: Vec<usize> = masks.iter().filter_map(|v| v[0].or(Some(mk))).collect();
            let alt_variants: Vec<usize> = masks.iter().filter_map(|v| v[1].or(am)).collect();
            m.light = Some(SLight {
                texture: mk,
                variants: if variants.len() == masks.len() {
                    variants
                } else {
                    Vec::new()
                },
                alt: am,
                alt_variants: if alt_variants.len() == masks.len() {
                    alt_variants
                } else {
                    Vec::new()
                },
            });
        }
        self.out.materials.push(m);
        let id = self.out.materials.len() - 1;
        self.materials.insert(key, id);
        id
    }

    fn mesh(&mut self, gi: usize) -> Option<usize> {
        if let Some(&m) = self.meshes.get(&gi) {
            return m;
        }
        let g = &self.v.meshes[gi];
        let mut d = SMesh {
            name: g.name.clone(),
            ..SMesh::default()
        };
        let (mut cols, mut uvs, mut nors) = (Vec::new(), Vec::new(), Vec::new());
        let (mut any_c, mut any_uv, mut any_n) = (false, false, false);
        let nvar = self.v.variants.len();
        for pr in &g.prims {
            let p = &pr.prim;
            let nv = p.pos.len();
            let base = d.positions.len() as u32;
            d.positions.extend(&p.pos);
            if p.col.is_empty() {
                cols.extend(std::iter::repeat_n([1.0; 4], nv));
            } else {
                any_c = true;
                cols.extend(&p.col);
            }
            if pr.textured {
                any_uv = true;
                uvs.extend(&p.uv);
            } else {
                uvs.extend(std::iter::repeat_n([0.0; 2], nv));
            }
            if p.nor.is_empty() {
                nors.extend(std::iter::repeat_n([0.0, 1.0, 0.0], nv));
            } else {
                any_n = true;
                nors.extend(&p.nor);
            }
            let (mut vt, mut va, mut vm) = (Vec::new(), Vec::new(), Vec::new());
            if let Some(maps) = pr.variants.as_ref().filter(|_| nvar > 1) {
                vt = vec![None; nvar];
                va = vec![None; nvar];
                vm = vec![[None; 2]; nvar];
                for (v, &mi) in maps.iter().enumerate() {
                    let tex = self.base(mi);
                    let alt = self.alt(mi);
                    let lm = self.masks(mi).unwrap_or([None; 2]);
                    if v < nvar {
                        vt[v] = tex;
                        va[v] = alt;
                        vm[v] = lm;
                    }
                }
            }
            if va.iter().all(Option::is_none) {
                va.clear();
            }
            if vm.iter().all(|m| m[0].is_none() && m[1].is_none()) {
                vm.clear();
            }
            let mat = self.material(pr.material, vt, va, vm);
            d.parts.push((d.indices.len() as u32, p.idx.len() as u32, mat));
            d.indices.extend(p.idx.iter().map(|i| i + base));
        }
        let id = if d.parts.is_empty() {
            None
        } else {
            d.colors = any_c.then_some(cols);
            d.uvs = any_uv.then_some(uvs);
            d.normals = any_n.then_some(nors);
            self.out.meshes.push(d);
            Some(self.out.meshes.len() - 1)
        };
        self.meshes.insert(gi, id);
        id
    }
}

/// Loads a view as a scene.
pub fn load(v: &View) -> Scene {
    let mut l = Loader {
        v,
        out: Scene::default(),
        images: HashMap::new(),
        materials: HashMap::new(),
        meshes: HashMap::new(),
    };
    for (ni, n) in v.nodes.iter().enumerate() {
        if let Some(m) = l.mesh(n.mesh) {
            l.out.instances.push(SInst { mesh: m, node: ni });
        }
    }
    l.out
}
