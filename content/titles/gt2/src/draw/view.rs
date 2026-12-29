//! One car model (day or night) as drawing parts: the textures, materials, meshes and placed meshes the renderer
//! draws, in the order legacy's car view gave them (gt2-car `view.rs`, view revision 4, with the game's inputs:
//! the executable's wheel templates, the reflection map of the light set, the light rows in the shader, the PS1
//! finish, the curves level). Legacy wrote this as a glTF and loaded it back; here the same parts are built in
//! memory, with the loader's order (a texture is made where a material first uses it, a material where a mesh
//! first draws with it).

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::models::records::material::{Alpha, Blend, LayerKind, Ps1Sort, SortRule};

use super::cdo::{self, Face, Lod, Model, corners, textured};
use super::cdp::{self, HEIGHT, Texture, WIDTH};
use super::layers::{self, STri, Vert};
use super::tim::Tim;
use super::wheel::{self, Templates, Tire};

/// The reflection pass's strength (DrawInfo +4 at its maximum, 96 of 0x80, ovl0 800140A4).
pub const REFLECTION_STRENGTH: f32 = 0.75;
/// Every tread and hub face sorts this many meters deeper (the body wins where a tire pokes through a fender).
const TIRE_UNDER_BODY: f32 = 0.1;
/// The order of faces in one ordering-table slot, as a depth (meters).
const FACE_BIAS: f32 = 0.002;
/// Rows under the atlas cells: the first texel is the tread color.
const TREAD_ROWS: usize = 2;
/// Material flags beside the face flags (4 brake, 8 reflective): a tread strip (strip in bits 4-5), the hub, a
/// tread strip's outside (its black side).
const TREAD: u8 = 0x80;
const HUB: u8 = 0x40;
const OUTSIDE: u8 = 0x01;

/// The atlas of one paint: the 256 x 224 bitmap once per sub-palette the model uses, in a grid of at most 4
/// columns, a strip of [`TREAD_ROWS`] under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Atlas {
    pub cols: usize,
    pub rows: usize,
    pub bands: usize,
}

impl Atlas {
    pub fn new(n: usize) -> Atlas {
        let cols = n.clamp(1, 4);
        Atlas {
            cols,
            rows: n.max(1).div_ceil(cols),
            bands: n,
        }
    }
    pub fn size(&self) -> (u32, u32) {
        ((WIDTH * self.cols) as u32, (HEIGHT * self.rows + TREAD_ROWS) as u32)
    }
    /// Texel (u, v) of band `band` as a UV (texel center).
    pub fn uv(&self, band: usize, u: f32, v: f32) -> [f32; 2] {
        let (c, r) = (band % self.cols, band / self.cols);
        [
            ((c * WIDTH) as f32 + u + 0.5) / (WIDTH * self.cols) as f32,
            ((r * HEIGHT) as f32 + v + 0.5) / (HEIGHT * self.rows + TREAD_ROWS) as f32,
        ]
    }
    pub fn tread_uv(&self) -> [f32; 2] {
        [
            0.5 / (WIDTH * self.cols) as f32,
            ((HEIGHT * self.rows) as f32 + 0.5) / (HEIGHT * self.rows + TREAD_ROWS) as f32,
        ]
    }
}

/// The tread color: palette entry 0 as resident 8006146C stores it (5-bit channels shifted left 3).
fn tread_rgb(c: u16) -> [u8; 3] {
    let f = |v: u16| ((((v & 31) << 3) as f32 / 255.0) * 255.0).round() as u8;
    [f(c), f(c >> 5), f(c >> 10)]
}

/// One paint's atlas image (RGBA).
fn atlas_rgba(pixels: &[u8], colors: &[[u16; 16]], pals: &[u8]) -> Vec<u8> {
    let tread = tread_rgb(colors[0][0]);
    let a = Atlas::new(pals.len());
    let (w, h) = a.size();
    let mut out = vec![0u8; (w * h * 4) as usize];
    for (band, &s) in pals.iter().enumerate() {
        let pal = &colors[usize::from(s)];
        let (c, r) = (band % a.cols, band / a.cols);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let o = (((r * HEIGHT + y) * w as usize) + c * WIDTH + x) * 4;
                out[o..o + 4].copy_from_slice(&cdp::rgba(pal[usize::from(pixels[y * WIDTH + x])]));
            }
        }
    }
    let o = (a.rows * HEIGHT * w as usize) * 4;
    out[o..o + 4].copy_from_slice(&[tread[0], tread[1], tread[2], 255]);
    out
}

/// 255 when color `k` of sub-palette `s` is lit by the light rows, 0 when its keep bit is set.
fn lit(keep: &[u16; 16], s: u8, k: u8) -> u8 {
    if keep[usize::from(s) & 15] >> (k & 15) & 1 != 0 {
        0
    } else {
        255
    }
}

/// One paint's light mask in [`atlas_rgba`]'s layout, as gray RGBA.
fn atlas_mask(pixels: &[u8], keep: &[u16; 16], pals: &[u8]) -> Vec<u8> {
    let a = Atlas::new(pals.len());
    let (w, h) = a.size();
    let mut out = vec![0u8; (w * h) as usize];
    for (band, &s) in pals.iter().enumerate() {
        let (c, r) = (band % a.cols, band / a.cols);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                out[((r * HEIGHT + y) * w as usize) + c * WIDTH + x] = lit(keep, s, pixels[y * WIDTH + x]);
            }
        }
    }
    out[a.rows * HEIGHT * w as usize] = lit(keep, 0, 0);
    out.iter().flat_map(|&v| [v, v, v, 255]).collect()
}

/// An image: size, RGBA rows, and whether it is sampled smooth (the reflection map) or nearest.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub smooth: bool,
}

/// A primitive's vertex data.
#[derive(Clone, Debug, Default)]
pub struct Prim {
    pub pos: Vec<[f32; 3]>,
    pub col: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    /// Normals, or the sort points of PS1-sorted faces (they ride in the same slot).
    pub nor: Vec<[f32; 3]>,
    pub idx: Vec<u32>,
    /// The GT2 face of each triangle (LOD bodies).
    pub face: Vec<u32>,
}

/// What a material's draw rules say.
#[derive(Clone, Debug, Default)]
pub struct Psx {
    pub reflection: Option<usize>,
    pub alt: Option<usize>,
    pub light: Option<(usize, Option<usize>)>,
    pub draw_layer: Option<i8>,
    pub layer_kind: Option<LayerKind>,
    pub faces: Option<Ps1Sort>,
    pub subtract: bool,
}

/// A view material.
#[derive(Clone, Debug)]
pub struct VMat {
    pub name: String,
    /// The base image (textured materials).
    pub image: Option<usize>,
    /// Alpha-tested at 0.5 (textured materials), else opaque (or the shadow's blend).
    pub mask: bool,
    pub double_sided: bool,
    pub psx: Psx,
}

/// A view primitive: its vertices, its material, and with several paints the material of each paint.
#[derive(Clone, Debug)]
pub struct VPrim {
    pub prim: Prim,
    pub material: usize,
    pub textured: bool,
    pub variants: Option<Vec<usize>>,
}

/// A view mesh.
#[derive(Clone, Debug)]
pub struct VMesh {
    pub name: String,
    pub prims: Vec<VPrim>,
}

/// A placed mesh, in drawing (node) order.
#[derive(Clone, Debug)]
pub struct VNode {
    pub name: String,
    pub mesh: usize,
    pub origin: [f64; 3],
    pub mirrored: bool,
    /// A wheel part (placed at `origin` under its wheel node).
    pub wheel: bool,
    /// The node's own data as written; empty when none.
    pub extras: String,
}

/// One built view.
#[derive(Clone, Debug)]
pub struct View {
    pub images: Vec<Image>,
    pub materials: Vec<VMat>,
    pub meshes: Vec<VMesh>,
    pub nodes: Vec<VNode>,
    /// The paint names (`paint 0 (A)`), when the car has more than one paint.
    pub variants: Vec<String>,
    /// The LOD max distances.
    pub lods: Vec<i64>,
    /// The wheels: (place, center, the nodes that draw it).
    pub wheels: Vec<(u8, [f64; 3], Vec<usize>)>,
    pub atlas: Atlas,
}

/// What a view is built from beyond the car's own files.
pub struct Inputs<'a> {
    pub templates: &'a Templates,
    /// The reflection map of the light set (`crstim.arc` element 3 day, 5 night).
    pub reflection: &'a Tim,
    /// The car code (layer rules).
    pub code: &'a str,
    pub night: bool,
    /// Apply the per-car layer rules.
    pub rules: bool,
    /// Where and how the wheels are laid.
    pub wheels: WheelRule,
}

/// Where and how a view lays the wheels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WheelRule {
    /// GT2's garage: the tire's middle at the menu x, the tire black seen from outside and the
    /// tread color inside ([`tread_faces`]).
    #[default]
    Garage,
    /// What legacy's gt2-car view (revision 4) laid in the OVol, the converted reference of `tests/draw.rs`: the
    /// tire's middle at the stored x (the tire's outer face), one two-sided tread material per strip (its back
    /// black, which the renderer does not draw: the tread color on both sides).
    Legacy,
}

fn metres(v: [i16; 3], unit: f64) -> [f32; 3] {
    [
        (f64::from(v[0]) * unit) as f32,
        (f64::from(v[1]) * unit) as f32,
        (f64::from(v[2]) * unit) as f32,
    ]
}

fn tris(n: usize) -> &'static [usize] {
    if n == 4 { &[0, 1, 2, 0, 2, 3] } else { &[0, 1, 2] }
}

/// Primitive key: (textured, flags, rank).
type Key = (bool, u8, i8);

fn lod_prims(l: &Lod, pals: &[u8], atlas: &Atlas) -> BTreeMap<Key, Prim> {
    let unit = l.unit();
    let mut g: BTreeMap<Key, Prim> = BTreeMap::new();
    let mut id = 0u32;
    for (li, list) in l.lists.iter().enumerate() {
        let tex = textured(li);
        let n = corners(li);
        for f in list {
            let face = id;
            id += 1;
            let p = g.entry((tex, f.flags & 0xC, 0)).or_default();
            let band = pals.iter().position(|&s| s == f.palette).unwrap_or(0);
            let base = p.pos.len() as u32;
            for k in 0..n {
                let v = l.vertices.get(usize::from(f.v[k])).copied().unwrap_or([0; 3]);
                p.pos.push(metres(v, unit));
                let nw = l.normals.get(usize::from(f.n[k])).copied().unwrap_or(0);
                let nv = cdo::normal_xyz(nw);
                let len = (nv[0] * nv[0] + nv[1] * nv[1] + nv[2] * nv[2]).sqrt();
                p.nor.push(if len > 0.0 {
                    nv.map(|x| (x / len) as f32)
                } else {
                    [0.0, 1.0, 0.0]
                });
                if tex {
                    p.uv.push(face_uv(f, k, band, atlas));
                } else {
                    let c = f.color;
                    p.col.push([
                        (c & 255) as f32 / 255.0,
                        ((c >> 8) & 255) as f32 / 255.0,
                        ((c >> 16) & 255) as f32 / 255.0,
                        1.0,
                    ]);
                }
            }
            p.idx.extend(tris(n).iter().map(|&k| base + k as u32));
            p.face.extend(std::iter::repeat_n(face, n - 2));
        }
    }
    g
}

fn face_uv(f: &Face, k: usize, band: usize, atlas: &Atlas) -> [f32; 2] {
    let c = f.uv[k];
    atlas.uv(band, f32::from(c[0]), f32::from(c[1]))
}

/// The draw layers of one LOD ([`layers`]): movers laid onto their anchors, every triangle in the primitive of its
/// rank.
fn apply_layers(g: &mut BTreeMap<Key, Prim>, l: &Lod, inp: &Inputs, lod: usize) {
    let info = layers::face_infos(l);
    let (cls, reach) = layers::resolve(&info, inp.code, inp.night, lod, inp.rules);
    let keys: Vec<Key> = g.keys().copied().collect();
    let mut soup = Vec::new();
    for (pi, k) in keys.iter().enumerate() {
        let p = &g[k];
        for (t, c) in p.idx.chunks(3).enumerate() {
            let v = |i: u32| {
                let i = i as usize;
                Vert {
                    pos: p.pos[i],
                    nor: p.nor.get(i).copied().unwrap_or([0.0; 3]),
                    col: p.col.get(i).copied().unwrap_or([0.0; 4]),
                    uv: p.uv.get(i).copied().unwrap_or([0.0; 2]),
                }
            };
            soup.push(STri {
                part: pi as u32,
                face: p.face.get(t).copied(),
                c: [v(c[0]), v(c[1]), v(c[2])],
                rank: 0,
            });
        }
    }
    if !layers::apply(&mut soup, &info, &cls, &reach) {
        return;
    }
    let had: Vec<[bool; 3]> = keys
        .iter()
        .map(|k| [!g[k].nor.is_empty(), !g[k].col.is_empty(), !g[k].uv.is_empty()])
        .collect();
    g.clear();
    for t in &soup {
        let k = keys[t.part as usize];
        let [hn, hc, hu] = had[t.part as usize];
        let p = g.entry((k.0, k.1, t.rank)).or_default();
        for v in &t.c {
            p.idx.push(p.pos.len() as u32);
            p.pos.push(v.pos);
            if hn {
                p.nor.push(v.nor);
            }
            if hc {
                p.col.push(v.col);
            }
            if hu {
                p.uv.push(v.uv);
            }
        }
        if let Some(f) = t.face {
            p.face.push(f);
        }
    }
}

fn flag_name(flags: u8) -> &'static str {
    match flags & 0xC {
        4 => " brake",
        8 => " reflective",
        12 => " brake reflective",
        _ => "",
    }
}

/// The class a material of rank `layer` shows: over the body a decal (a lamp with the brake flag), under it an
/// inner panel.
fn layer_kind(flags: u8, layer: i8) -> LayerKind {
    match layer {
        0 => LayerKind::Body,
        l if l < 0 => LayerKind::Inner,
        _ if flags & 4 != 0 => LayerKind::Lamp,
        _ => LayerKind::Decal,
    }
}

fn kind_name(k: LayerKind) -> &'static str {
    match k {
        LayerKind::Body => "body",
        LayerKind::Inner => "inner",
        LayerKind::Decal => "decal",
        LayerKind::Lamp => "lamp",
        LayerKind::Plain => "plain",
    }
}

/// The tread strips' faces. GT2 (resident 80066E08) draws each quad unculled, in the tread color on its
/// front (clockwise on the screen) and black on its back: seen from outside the tire (its outer sidewall, its tread,
/// and from the car's other side its inner face) every quad shows its black back, so GT2's tires are black rubber;
/// the tread color shows only on the inside. The renderer draws a
/// material in one color on both sides, so each strip is two single-sided materials over the same triangles (wound
/// counter-clockwise seen from outside, [`wheel_tri`]): the inside (textured, the tread color texel, its front the
/// inside) and `outside` (untextured black, its front the outside; in their own meshes and parts (`lod0 tread
/// outside`) after every other node, so the texture set and the parts, meshes and materials before them stay as
/// they were). The renderer flips the culled side of the mirrored left wheels.
fn tread_faces(strip: usize, outside: bool, rule: WheelRule) -> Ps1Sort {
    if rule == WheelRule::Legacy {
        return Ps1Sort {
            back: Some([0.0, 0.0, 0.0]),
            rule: SortRule::Corners,
            bias: TIRE_UNDER_BODY + strip as f32 * FACE_BIAS,
            front_ccw: false,
            cull: false,
            back_far: false,
        };
    }
    Ps1Sort {
        back: None,
        rule: SortRule::Corners,
        bias: TIRE_UNDER_BODY + strip as f32 * FACE_BIAS,
        front_ccw: outside,
        cull: true,
        back_far: false,
    }
}

/// The hub's faces (80067000: sorted at the hub center's depth, after the strips).
fn hub_faces() -> Ps1Sort {
    Ps1Sort {
        back: None,
        rule: SortRule::Point,
        bias: TIRE_UNDER_BODY + 3.0 * FACE_BIAS,
        front_ccw: true,
        cull: false,
        back_far: false,
    }
}

/// Wheel-local (template frame) to the right wheel's frame, meters.
fn wheel_pos(v: [i32; 3]) -> [f32; 3] {
    [v[2] as f32 / 4096.0, v[1] as f32 / 4096.0, -(v[0] as f32) / 4096.0]
}

/// A triangle wound counter-clockwise seen from outside the wheel; zero-area triangles dropped. `sort`: the point
/// each vertex's sort slot carries.
fn wheel_tri(p: &mut Prim, a: [f32; 3], b: [f32; 3], c: [f32; 3], uvs: [[f32; 2]; 3], sort: [f32; 3]) {
    let sub = |x: [f32; 3], y: [f32; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let (e1, e2) = (sub(b, a), sub(c, a));
    let n = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let area2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
    if area2 < 1e-14 {
        return;
    }
    let m = [
        (a[0] + b[0] + c[0]) / 3.0,
        (a[1] + b[1] + c[1]) / 3.0,
        (a[2] + b[2] + c[2]) / 3.0,
    ];
    let out = n[0] * m[0] + n[1] * m[1] + n[2] * m[2] >= 0.0;
    let (pts, uv) = if out {
        ([a, b, c], uvs)
    } else {
        ([a, c, b], [uvs[0], uvs[2], uvs[1]])
    };
    let base = p.pos.len() as u32;
    for k in 0..3 {
        p.pos.push(pts[k]);
        p.nor.push(sort);
        p.uv.push(uv[k]);
    }
    p.idx.extend([base, base + 1, base + 2]);
}

/// One tread strip: each item pair with the next makes a flat quad A_i B_i B_i+1 A_i+1.
fn tread_prim(strip: &[wheel::Item], tuv: [f32; 2]) -> Prim {
    let mut p = Prim::default();
    let w = |v: [i16; 3]| wheel_pos([i32::from(v[0]), i32::from(v[1]), i32::from(v[2])]);
    for k in 0..strip.len().saturating_sub(1) {
        let (a0, b0, a1, b1) = (w(strip[k].0), w(strip[k].1), w(strip[k + 1].0), w(strip[k + 1].1));
        wheel_tri(&mut p, a0, b0, b1, [tuv; 3], a1);
        wheel_tri(&mut p, a0, b1, a1, [tuv; 3], b0);
    }
    p
}

/// The hub: two textured quads over the square (+-h, +-h) at the hub plane, UVs (0,0) (47,0) (47,47) (0,47) at the
/// corners and (23,23) at the center, in sub-palette 0's band.
fn hub_prim(ty: &Tire, atlas: &Atlas, band: usize) -> Prim {
    let (h, z) = (ty.hub_half(), ty.hub_z());
    let c = [[-h, h], [h, h], [h, -h], [-h, -h]].map(|q| wheel_pos([q[0], q[1], z]));
    let centre = wheel_pos([0, 0, z]);
    let uv = |u: f32, v: f32| atlas.uv(band, u, v);
    let t = [uv(0.0, 0.0), uv(47.0, 0.0), uv(47.0, 47.0), uv(0.0, 47.0)];
    let tc = uv(23.0, 23.0);
    let mut p = Prim::default();
    for (a, b) in [(1usize, 0usize), (0, 3), (3, 2), (2, 1)] {
        wheel_tri(&mut p, c[a], c[b], centre, [t[a], t[b], tc], centre);
    }
    p
}

/// Builds one view of model `m` with texture `t`.
pub fn build(m: &Model, t: &Texture, inp: &Inputs) -> Result<View, Error> {
    let mut pals = m.used_palettes();
    if !pals.contains(&0) {
        pals.insert(0, 0);
    }
    let atlas = Atlas::new(pals.len());
    let garage = inp.wheels == WheelRule::Garage;
    let np = t.paints.len();
    let nk = np;
    let key_name = |p: usize| format!("paint {p} ({})", t.codes.get(p).copied().unwrap_or('?'));

    let mut images: Vec<Image> = Vec::new();
    let image = |rgba: Vec<u8>, smooth: bool| {
        let (w, h) = if smooth { (0, 0) } else { atlas.size() };
        Image {
            width: w,
            height: h,
            rgba,
            smooth,
        }
    };
    // the paint images (image k = paint k), then their light masks (byte-identical masks share one image)
    let mut masks: Vec<usize> = Vec::new();
    let mut add_mask = |rgba: Vec<u8>, images: &mut Vec<Image>| -> usize {
        if let Some(&i) = masks.iter().find(|&&i| images[i].rgba == rgba) {
            return i;
        }
        images.push(image(rgba, false));
        masks.push(images.len() - 1);
        images.len() - 1
    };
    for p in &t.paints {
        images.push(image(atlas_rgba(&t.pixels, &p.colors, &pals), false));
    }
    let mut mask_of = Vec::new();
    for p in &t.paints {
        mask_of.push(add_mask(atlas_mask(&t.pixels, &p.keep, &pals), &mut images));
    }
    // the reflection map
    let refl = inp.reflection;
    images.push(Image {
        width: refl.width,
        height: refl.height,
        rgba: refl.rgba(),
        smooth: true,
    });
    let reflection = images.len() - 1;
    // brake lamps: the next sub-palette's colors while the car brakes (resident 800616A8)
    let has_brake = m
        .lods
        .iter()
        .any(|l| l.lists[2].iter().chain(&l.lists[3]).any(|f| f.flags & 4 != 0));
    let mut brake_of = Vec::new();
    let mut brake_mask_of = Vec::new();
    if has_brake {
        let lit_pals: Vec<u8> = pals.iter().map(|&p| (p + 1).min(15)).collect();
        for p in &t.paints {
            images.push(image(atlas_rgba(&t.pixels, &p.colors, &lit_pals), false));
            brake_of.push(images.len() - 1);
        }
        for p in &t.paints {
            brake_mask_of.push(add_mask(atlas_mask(&t.pixels, &p.keep, &lit_pals), &mut images));
        }
    }

    let mut materials: Vec<VMat> = Vec::new();
    let mut tex_mat: BTreeMap<(usize, u8, i8), usize> = BTreeMap::new();
    let mut col_mat: BTreeMap<(u8, i8), usize> = BTreeMap::new();
    let flagx = |flags: u8, layer: i8| {
        let mut x = Psx::default();
        if flags & 8 != 0 {
            x.reflection = Some(reflection);
        }
        if layer == 0 && flags & (TREAD | HUB) == 0 {
            x.layer_kind = Some(LayerKind::Body);
        }
        if layer != 0 {
            x.draw_layer = Some(layer);
            x.layer_kind = Some(layer_kind(flags, layer));
        }
        x
    };
    let mut mat_for = |tex: bool, ki: usize, flags: u8, layer: i8, materials: &mut Vec<VMat>| -> usize {
        let layer_name = if layer != 0 {
            format!(" layer {layer:+} {}", kind_name(layer_kind(flags, layer)))
        } else {
            String::new()
        };
        if tex {
            *tex_mat.entry((ki, flags, layer)).or_insert_with(|| {
                let mut x = flagx(flags, layer);
                if flags & 4 != 0 && has_brake {
                    x.alt = Some(brake_of[ki]);
                }
                if flags & TREAD != 0 {
                    x = Psx {
                        faces: Some(tread_faces(
                            usize::from(flags >> 4) & 3,
                            flags & OUTSIDE != 0,
                            inp.wheels,
                        )),
                        ..Psx::default()
                    };
                }
                if flags & HUB != 0 {
                    x = Psx {
                        faces: Some(hub_faces()),
                        ..Psx::default()
                    };
                }
                let alt_mask = (flags & 4 != 0).then(|| brake_mask_of.get(ki).copied()).flatten();
                x.light = Some((mask_of[ki], alt_mask));
                let suffix = if flags & TREAD != 0 {
                    [" tread sidewall", " tread", " tread inner sidewall"][usize::from(flags >> 4) & 3].to_string()
                } else if flags & HUB != 0 {
                    " hub".to_string()
                } else {
                    String::new()
                };
                materials.push(VMat {
                    name: format!("{}{}{suffix}{layer_name}", key_name(ki), flag_name(flags)),
                    image: Some(ki),
                    mask: true,
                    double_sided: flags & HUB != 0 || (flags & TREAD != 0 && !garage),
                    psx: x,
                });
                materials.len() - 1
            })
        } else {
            *col_mat.entry((flags, layer)).or_insert_with(|| {
                let (name, psx) = if flags & TREAD != 0 {
                    let strip = usize::from(flags >> 4) & 3;
                    let s = [" tread sidewall", " tread", " tread inner sidewall"][strip];
                    let faces = tread_faces(strip, flags & OUTSIDE != 0, inp.wheels);
                    (
                        format!("untextured{s} outside"),
                        Psx {
                            faces: Some(faces),
                            ..Psx::default()
                        },
                    )
                } else {
                    (
                        format!("untextured{}{layer_name}", flag_name(flags)),
                        flagx(flags, layer),
                    )
                };
                materials.push(VMat {
                    name,
                    image: None,
                    mask: false,
                    double_sided: false,
                    psx,
                });
                materials.len() - 1
            })
        }
    };

    let mut meshes: Vec<VMesh> = Vec::new();
    let mut nodes: Vec<VNode> = Vec::new();
    let mut prim_of = |p: Prim, tex: bool, flags: u8, layer: i8, materials: &mut Vec<VMat>| -> VPrim {
        let def = mat_for(tex, 0, flags, layer, materials);
        let variants = (tex && nk > 1).then(|| (0..nk).map(|k| mat_for(true, k, flags, layer, materials)).collect());
        VPrim {
            prim: p,
            material: def,
            textured: tex,
            variants,
        }
    };
    for (i, l) in m.lods.iter().enumerate() {
        let mut g = lod_prims(l, &pals, &atlas);
        apply_layers(&mut g, l, inp, i);
        let mut prims = Vec::new();
        for ((tex, flags, layer), p) in g {
            if p.idx.is_empty() {
                continue;
            }
            prims.push(prim_of(p, tex, flags, layer, &mut materials));
        }
        meshes.push(VMesh {
            name: format!("lod{i}"),
            prims,
        });
        let dist = m.lod_dist.get(i).copied().unwrap_or(0);
        nodes.push(VNode {
            name: format!("lod{i}"),
            mesh: meshes.len() - 1,
            origin: [0.0; 3],
            mirrored: false,
            wheel: false,
            extras: format!(
                "{{\"gt2_faces\":{},\"gt2_lod\":{i},\"gt2_max_distance\":{dist},\"gt2_scale\":{},\"gt2_unknown_4e\":{},\"gt2_vertices\":{}}}",
                l.face_count(),
                l.scale,
                l.unknown_4e,
                l.vertices.len()
            ),
        });
    }

    // the shadow: flat on its plane, drawn subtractive (resident 8006791C); a face's first two vertices take
    // its color (bit 31: white, else black), the others white; a quad as v0 v1 v3, v1 v3 v2
    {
        let s = &m.shadow;
        let unit = 2f64.powi(i32::from(s.scale) - 16) / 4096.0;
        let mut p = Prim::default();
        let mut put = |f: &cdo::ShadowFace, order: &[usize]| {
            if order.iter().any(|&k| usize::from(f.v[k]) >= s.vertices.len()) {
                return;
            }
            let c = if f.b31 { 1.0 } else { 0.0 };
            for &k in order {
                let v = s.vertices[usize::from(f.v[k])];
                p.idx.push(p.pos.len() as u32);
                p.pos.push([
                    (f64::from(v[0]) * unit) as f32,
                    (f64::from(s.y) * unit) as f32,
                    (f64::from(v[1]) * unit) as f32,
                ]);
                let g = if k < 2 { c } else { 1.0 };
                p.col.push([g, g, g, 1.0]);
            }
        };
        for f in &s.tris {
            put(f, &[0, 1, 2]);
        }
        for f in &s.quads {
            put(f, &[0, 1, 3]);
            put(f, &[1, 3, 2]);
        }
        materials.push(VMat {
            name: "shadow".into(),
            image: None,
            mask: false,
            double_sided: true,
            psx: Psx {
                subtract: true,
                ..Psx::default()
            },
        });
        let mat = materials.len() - 1;
        if !p.idx.is_empty() {
            meshes.push(VMesh {
                name: "shadow".into(),
                prims: vec![VPrim {
                    prim: p,
                    material: mat,
                    textured: false,
                    variants: None,
                }],
            });
            nodes.push(VNode {
                name: "shadow".into(),
                mesh: meshes.len() - 1,
                origin: [0.0; 3],
                mirrored: false,
                wheel: false,
                extras: format!("{{\"gt2_scale\":{},\"gt2_unknown\":{}}}", s.scale, s.unknown),
            });
        }
    }

    // the wheels at the garage's centers: the game's own tires (garage size) and hubs
    let mut axle_meshes: Vec<Vec<(String, usize)>> = Vec::new();
    for (k, label) in [(0usize, "front"), (2, "rear")] {
        let ty = Tire::menu(m.menu_wheels[k], m.menu_wheels[k + 1]);
        let mut list = Vec::new();
        for (li, lod) in inp.templates.iter().enumerate() {
            let strips = wheel::scale_strips(lod, &ty);
            let mut prims = Vec::new();
            for (si, strip) in strips.iter().enumerate() {
                // the inside in the tread color (the outside after the hubs, see [`tread_faces`])
                let pr = tread_prim(strip, atlas.tread_uv());
                if pr.idx.is_empty() {
                    continue;
                }
                let f = TREAD | (si.min(2) as u8) << 4;
                prims.push(prim_of(pr, true, f, 0, &mut materials));
            }
            meshes.push(VMesh {
                name: format!("{label} tread lod{li}"),
                prims,
            });
            list.push((format!("lod{li} tread"), meshes.len() - 1));
        }
        let band = pals.iter().position(|&s| s == 0).unwrap_or(0);
        let pr = hub_prim(&ty, &atlas, band);
        let v = prim_of(pr, true, HUB, 0, &mut materials);
        meshes.push(VMesh {
            name: format!("{label} hub"),
            prims: vec![v],
        });
        list.push(("hub".to_string(), meshes.len() - 1));
        axle_meshes.push(list);
    }
    let base = nodes.len();
    let mut ancestors: Vec<Vec<usize>> = (0..base).map(|j| vec![j + 1, 0]).collect();
    let mut centres = Vec::new();
    let mut next = base + 2;
    for (i, w) in m.wheels.iter().enumerate() {
        // GT2's garage place (resident 800613A0): the stored y and z with the menu x (w[3]), the
        // tire's middle; the stored x is the tire's outer face. The node's
        // translation as written (f32 meters) and read back.
        let x = if garage { 3 } else { 0 };
        let origin = [x, 1, 2].map(|k| f64::from(f32::from(w[k]) / 4096.0));
        let wheel_node = next;
        next += 1;
        for (n, mi) in &axle_meshes[i / 2] {
            ancestors.push(vec![next, wheel_node, base + 1, 0]);
            next += 1;
            nodes.push(VNode {
                name: n.clone(),
                mesh: *mi,
                origin,
                mirrored: i % 2 == 0,
                wheel: true,
                extras: String::new(),
            });
        }
        centres.push(origin);
    }
    // GT2's garage: each tread's outside in black, its own meshes and parts after every other node (so the parts,
    // meshes and materials before them stay as they were; see [`tread_faces`])
    if garage {
        let mut outside: Vec<Vec<(String, usize)>> = Vec::new();
        for (k, label) in [(0usize, "front"), (2, "rear")] {
            let ty = Tire::menu(m.menu_wheels[k], m.menu_wheels[k + 1]);
            let mut list = Vec::new();
            for (li, lod) in inp.templates.iter().enumerate() {
                let mut prims = Vec::new();
                for (si, strip) in wheel::scale_strips(lod, &ty).iter().enumerate() {
                    let mut pr = tread_prim(strip, [0.0; 2]);
                    if pr.idx.is_empty() {
                        continue;
                    }
                    pr.uv.clear();
                    pr.col = vec![[0.0, 0.0, 0.0, 1.0]; pr.pos.len()];
                    let f = TREAD | (si.min(2) as u8) << 4 | OUTSIDE;
                    prims.push(prim_of(pr, false, f, 0, &mut materials));
                }
                meshes.push(VMesh {
                    name: format!("{label} tread lod{li} outside"),
                    prims,
                });
                list.push((format!("lod{li} tread outside"), meshes.len() - 1));
            }
            outside.push(list);
        }
        for (i, &origin) in centres.iter().enumerate() {
            for (n, mi) in &outside[i / 2] {
                ancestors.push(Vec::new());
                nodes.push(VNode {
                    name: n.clone(),
                    mesh: *mi,
                    origin,
                    mirrored: i % 2 == 0,
                    wheel: true,
                    extras: String::new(),
                });
            }
        }
    }
    // The parts of each wheel as legacy's adapter found them (gt2-ovol car.rs `adapt_exact`): it walked each
    // instance's node up its parents (numbered in the loaded tree's order: the root, the LOD and shadow nodes,
    // `wheels`, each wheel before its parts) and compared with the wheel node's number in the file (written in
    // creation order: each wheel's parts before the wheel, `wheels` and the root last). The numbers mostly differ,
    // so a wheel lists the instance whose loaded number equals its file number (its second part, `lod1 tread`):
    // kept as the converted OVol has it.
    let per = axle_meshes.first().map_or(0, Vec::len);
    let wheels = centres
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let file_index = base + i * (per + 1) + per;
            let parts = (0..nodes.len())
                .filter(|&n| ancestors[n].contains(&file_index))
                .collect();
            (i as u8, c, parts)
        })
        .collect();
    let variants = if nk > 1 {
        (0..nk).map(key_name).collect()
    } else {
        Vec::new()
    };
    Ok(View {
        images,
        materials,
        meshes,
        nodes,
        variants,
        lods: m.lod_dist.iter().map(|&d| i64::from(d)).collect(),
        wheels,
        atlas,
    })
}

/// The alpha of a view material.
pub fn alpha(m: &VMat) -> Alpha {
    if m.psx.subtract {
        Alpha::Blend {
            mode: Blend::Subtract,
            stp: false,
        }
    } else if m.mask {
        Alpha::Clip { cutoff: 0.5 }
    } else {
        Alpha::Opaque
    }
}

#[cfg(test)]
mod tests;
