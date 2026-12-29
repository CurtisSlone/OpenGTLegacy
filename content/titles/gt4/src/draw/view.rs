//! A GT4 car's view: what legacy's car export (`gt4-peek` `export::write_car`, asset revision 4, as gt4-ovol's car
//! adapter 13 called it) wrote as a glTF, held in memory: pictures, materials, meshes of primitives and the node
//! tree.
//!
//! * `lod0`, `lod1`, `lod2`: the body (model 0) and model 1 of that level under the chosen switch cases, lifted so
//!   the ground is y = 0; the brake lamps (switch variable 0) as conditional parts (a material swapping in a clear
//!   picture while braking, or the other way round);
//! * `shadow`: model 2, flat at y = 0.005;
//! * `wheels` -> `wheel_K_<place>` (K 0 FL, 1 FR, 2 RL, 3 RR) with `rim` (CAR4 slot 4's model K scaled to the rim
//!   radius), `tire` (slot 7 front / slot 8 rear scaled to the tire), and the body's VM blocks (brake disc and
//!   caliper sprites) as `brake` / `brake_glow`, all in the right wheel's frame;
//! * paints: every `Pat0` paint applied to the body's model set; a texture whose picture changes gets a variant.

use std::collections::{BTreeMap, HashMap};

use ovol::format::Error;
use ovol::models::records::car::LitMaterial;
use ovol::models::records::draw::{
    GsState as Native, GsTest, GsTex, GsVertex, PartFacts, PartRole, SwitchCase, TexelAlpha, TexelMeaning, TexelPart,
};
use ovol::models::records::material::{Alpha, Blend, Wrap};

use super::cull::Cull;
use super::gs::Picture;
use super::mdls::Set;
use super::walk::{self, Batch, Draw, LodSeen, Look, Picks};
use super::wheels;

/// Where a batch sits in its program walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchAt {
    /// The model of the model set.
    pub model: u8,
    /// The draw's place in the walk.
    pub draw: u32,
    /// The batch within the draw's shape.
    pub batch: u16,
}

/// A batch's triangles in a primitive, with the facts the record keeps of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub tris: u32,
    pub state: Native,
    pub at: BatchAt,
    pub part: TexelPart,
}

/// A left-out pass's primitive key: its role's rank, its (texture set, texture), lit.
type ExtraKey = (u16, Option<(usize, usize)>, bool);

/// A batch with the texture set it reads and its place in its walk.
pub type Tagged = (Batch, Option<usize>, BatchAt);

/// The batch's draw state as the record keeps it: the walker's GS state, the batch's PRIM, and its texture's TEX0
/// TCC / TFX (texture set `s` of `set`). Registers the walker does not trace stay None.
pub fn native(b: &Batch, set: &Set, s: Option<usize>) -> Native {
    let g = &b.gs;
    let tex = s
        .and_then(|s| b.texture().and_then(|t| set.tex.get(s)?.entries.get(t).copied()))
        .map(|e| GsTex {
            tcc: (e >> 34) & 1 != 0,
            tfx: ((e >> 35) & 3) as u8,
        });
    let (n, c) = (
        b.verts.iter().any(|v| v.n.is_some()),
        b.verts.iter().any(|v| v.c.is_some()),
    );
    Native {
        prim: b.prim,
        alpha: g.alpha,
        fix: g.fix,
        test: GsTest {
            ate: g.ate,
            atst: g.atst.0,
            aref: g.atst.1,
            afail: g.atest,
            date: None,
            datm: None,
            zte: None,
            ztst: None,
        },
        fbmsk: g.fbmask,
        zmsk: !g.zwrite,
        tex,
        kind: None,
        light_program: None,
        vertex: match (n, c) {
            (false, false) => GsVertex::Plain,
            (true, false) => GsVertex::Normals,
            (false, true) => GsVertex::Colors,
            (true, true) => GsVertex::Both,
        },
        texel_alpha: TexelMeaning::Unknown,
    }
}

/// The role of a batch the shared drawing leaves out: the light-shadow hull, a frame-alpha mask, a sheen weighted by
/// the frame's alpha.
pub fn left_out_role(b: &Batch) -> PartRole {
    let abe = b.prim.is_some_and(|p| p & (1 << 6) != 0);
    if b.is_light_shadow() {
        PartRole::LightShadowHull
    } else if b.gs.fbmask & 0x00FF_FFFF == 0x00FF_FFFF {
        PartRole::Mask
    } else if abe && (b.gs.alpha >> 4) & 3 == 1 {
        PartRole::Sheen
    } else {
        PartRole::Other(0)
    }
}

/// A role's short name (extra parts' names).
fn role_name(r: PartRole) -> &'static str {
    match r {
        PartRole::LightShadowHull => "hull",
        PartRole::Mask => "mask",
        PartRole::Sheen => "sheen",
        _ => "other",
    }
}

/// The batches of `draws` (each with its place in the walk) with their texture sets, tagged with model `model`.
fn tagged(set: &Set, model: usize, draws: &[(u32, Draw)]) -> Result<Vec<Tagged>, Error> {
    let mut out = Vec::new();
    for (i, d) in draws {
        for (k, (b, s)) in walk::draw_batches(set, std::slice::from_ref(d))?
            .into_iter()
            .enumerate()
        {
            out.push((
                b,
                s,
                BatchAt {
                    model: model as u8,
                    draw: *i,
                    batch: k as u16,
                },
            ));
        }
    }
    Ok(out)
}

/// A walk's draws with their places.
fn numbered(draws: Vec<Draw>) -> Vec<(u32, Draw)> {
    draws.into_iter().enumerate().map(|(i, d)| (i as u32, d)).collect()
}

/// Where one axle's wheels sit (meters; GT4 cars face -z, so +x is the car's right).
#[derive(Clone, Copy, Debug)]
pub struct Axle {
    pub z: f32,
    /// Half the tread (RACINGMODIFY +2 / +4).
    pub x: f32,
    /// The hub's inset per side (RACINGMODIFY +19 / +20): the wheel centers at +-(x - inset).
    pub inset: f32,
    pub radius: f32,
    pub rim_radius: f32,
    pub width: f32,
}

/// Switch variable 0: case 1 = the brake lamps on.
pub const VAR_BRAKE: u16 = 0;
/// Switch variable 7: case 1 = the lamps lit (what GT4 draws at dusk and night).
pub const VAR_LAMPS: u16 = 7;
/// The body program's VM blocks, switch variables 11..14: case 0 draws what GT4's VM places at each wheel.
pub const VM_VARS: [u16; 4] = [11, 12, 13, 14];
/// The unit tire's tread radius (CAR4 slots 7 / 8, model 0).
pub const UNIT_TIRE_RADIUS: f32 = 1.317;
/// The instance flag of a braking car (the alt texture's switch).
pub const BRAKE_FLAG: u32 = 1;

/// A picture file of the view.
#[derive(Clone, Debug)]
pub struct File {
    /// Its name (`b0_t001_p0`, `clear`, `white`).
    pub name: String,
    pub pic: Picture,
}

/// A view material.
#[derive(Clone, Debug)]
pub struct VMat {
    pub name: String,
    /// The base texture (an image of the view).
    pub texture: Option<usize>,
    /// The texture swapped in while braking (an image of the view).
    pub alt: Option<usize>,
    pub alpha: Alpha,
    /// The base color factor (the car export's 1.0; a course's GS scale).
    pub base_color: [f32; 4],
    pub double_sided: bool,
    /// An explicit depth write (None: the renderer's rule).
    pub depth_write: Option<bool>,
    /// The draw layer (negative: behind).
    pub draw_layer: i8,
    /// Drawn only under this switch case (the brake lamps).
    pub when: Option<SwitchCase>,
    /// Its source picture's texel alpha.
    pub texels: Option<TexelAlpha>,
    /// The lit triangles drawn with it per lighting material they name (the texture word's bits 9..15, 1-based in
    /// their own set's table; here in the car's, [`lit_table`]).
    pub lit_votes: BTreeMap<u8, u32>,
    /// The texture's wrap per axis (u, v): its GS CLAMP register ([`super::mdls::clamp_wrap`]): a course's
    /// signs, and the halves of a car body that repeat one picture (the Alfa 155's tail).
    pub wrap: [Wrap; 2],
}

impl VMat {
    /// A material with the car export's defaults: white, single sided, no depth or layer setting.
    pub fn new(name: String, texture: Option<usize>, alt: Option<usize>, alpha: Alpha) -> VMat {
        VMat {
            name,
            texture,
            alt,
            alpha,
            base_color: [1.0; 4],
            double_sided: false,
            depth_write: None,
            draw_layer: 0,
            when: None,
            texels: None,
            lit_votes: BTreeMap::new(),
            wrap: [Wrap::Clamp; 2],
        }
    }

    /// The lighting material most of its lit triangles name (0-based in the car's table; ties: the lower), None
    /// when none names one.
    pub fn lit_material(&self) -> Option<u8> {
        self.lit_votes
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(k, _)| k - 1)
    }
}

/// A primitive.
#[derive(Clone, Debug, Default)]
pub struct Prim {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub col: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
    pub material: usize,
    /// (variant, material) pairs.
    pub variants: Vec<(usize, usize)>,
    /// The batches drawn, in order.
    pub runs: Vec<Run>,
    /// Per triangle, its course draw order key (the course draw facts, the course view; empty: none).
    pub order: Vec<u64>,
    /// Lit triangles per `MDLS` lighting material named (1-based).
    pub lit_votes: BTreeMap<u8, u32>,
}

/// A view mesh.
#[derive(Clone, Debug)]
pub struct VMesh {
    pub name: String,
    pub prims: Vec<Prim>,
}

/// A view node.
#[derive(Clone, Debug, Default)]
pub struct VNode {
    pub name: String,
    pub mesh: Option<usize>,
    pub children: Vec<usize>,
    pub translation: Option<[f64; 3]>,
    pub scale: Option<[f64; 3]>,
    /// The node's extras as legacy's loader kept them (JSON text; empty for none).
    pub extras: String,
    /// A wheel node's radius (meters).
    pub radius_m: Option<f32>,
    /// What its mesh is in the game's drawing (None: no mesh).
    pub part: Option<PartFacts>,
}

/// A car view.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub files: Vec<File>,
    /// Per glTF image (= glTF texture): its file.
    pub images: Vec<usize>,
    pub materials: Vec<VMat>,
    pub meshes: Vec<VMesh>,
    pub nodes: Vec<VNode>,
    pub root: usize,
    /// The paints' names.
    pub variants: Vec<String>,
    /// The switches met walking the body's models 0 and 1: (model, variable, cases).
    pub switches: Vec<(usize, u16, u8)>,
    /// The body's LOD 0 box (model 0, before the lift).
    pub lod0_box: ([f32; 3], [f32; 3]),
    /// The passes the view leaves out (the light-shadow hull, sheen, frame-alpha masks) as a view of their own
    /// (None: not collected).
    pub extra: Option<Box<View>>,
    /// Per level of detail, the body's LOD switches met (models 0 and 1): (model, switch).
    pub lod_ops: Vec<Vec<(u8, LodSeen)>>,
}

/// A view's inputs.
pub struct CarIn<'a> {
    pub car4: &'a [u8],
    pub pat: Option<&'a [u8]>,
    pub picks: Picks,
    pub axles: Option<(Axle, Axle)>,
    /// Meters added to every body y so the ground is y = 0.
    pub lift: f32,
    /// The wheel placement rule ([`super::wheels`]).
    pub rule: super::wheels::Rule,
}

/// The batches of a wheel model that are drawn with the face picture (texture set 3), one answer per batch.
///
/// The mark is texture word bit 9, the lowest bit of the lighting material's number: on most cars the face has
/// material 1. On 61 cars the barrel has it and the face has 2 (on 4 more no batch has it), so the face would be
/// drawn with the barrel's shading strip, a smaller picture. There the face is the blended batch over the whole
/// picture, and the barrel keeps the strip its program selected. A face whose program selected a picture as large as
/// the face picture itself stays as it is, as does every other wheel.
///
/// On 93 cars the program selects no set for the face at all. 80 of them have the mark; on the other 13 such a textured
/// batch is the face as well (it was drawn plain).
fn face_batches(wheel: &Set, bs: &[Tagged]) -> Vec<bool> {
    let mut face = shaped_face(wheel, bs).unwrap_or_else(|| bs.iter().map(|t| t.0.tex & 0x200 != 0).collect());
    for (f, t) in face.iter_mut().zip(bs) {
        *f |= without_set(t);
    }
    face
}

/// A textured batch of the wheel as drawn (not one of the passes left out: the sheen and its masks) whose program
/// selected no texture set.
fn without_set(t: &Tagged) -> bool {
    t.1.is_none() && t.0.texture().is_some() && t.0.look().is_some() && !t.0.tris.is_empty()
}

/// [`face_batches`]' answer where the mark is not on the face; None: the mark holds.
fn shaped_face(wheel: &Set, bs: &[Tagged]) -> Option<Vec<bool>> {
    let marked: Vec<bool> = bs.iter().map(|t| t.0.tex & 0x200 != 0).collect();
    let side = |s: usize| wheel.picture(s, 0).map(|p| p.w.min(p.h));
    let strip = |s: Option<usize>| s.and_then(side).is_some_and(|w| side(3).is_some_and(|f| w < f));
    let whole = |b: &Batch| {
        let end = |k: usize, low: bool| {
            let uv = b.verts.iter().map(|v| v.uv[k]);
            if low { uv.fold(f32::MAX, f32::min) <= 0.05 } else { uv.fold(f32::MIN, f32::max) >= 0.95 }
        };
        b.look() == Some(Look::Blend) && b.texture() == Some(0) && (0..2).all(|k| end(k, true) && end(k, false))
    };
    let shape: Vec<bool> = bs.iter().map(|t| strip(t.1) && whole(&t.0)).collect();
    let found = shape.iter().any(|&s| s) && !marked.iter().zip(&shape).any(|(&m, &s)| m && s);
    found.then_some(shape)
}

/// Whether a car file's wheels have their face found by its shape, and whether some batch without the mark is the face
/// because its program selected no set (for the disc test).
pub fn unmarked_faces(d: &[u8]) -> Result<(bool, bool), Error> {
    let Some(s) = car4(d)?.into_iter().find(|s| s.0 == 4) else {
        return Ok((false, false));
    };
    let wheel = Set::new(d[s.1..s.1 + s.2].to_vec())?;
    let (draws, _) = walk::model_draws(&wheel, 0, 0, &Picks::new())?;
    let bs = tagged(&wheel, 0, &numbered(draws))?;
    let plain = bs.iter().any(|t| without_set(t) && t.0.tex & 0x200 == 0);
    Ok((shaped_face(&wheel, &bs).is_some(), plain))
}

/// A CAR4 section: (slot, offset, length, tag).
pub type Section = (usize, usize, usize, [u8; 4]);

/// A CAR4 file's sections: (slot, offset, length, tag). `CAR4`: 0x08 u32 the file size, 0x10 ten u32 section
/// offsets (0 = absent); a section runs to the next higher offset.
pub fn car4(d: &[u8]) -> Result<Vec<Section>, Error> {
    if d.get(..4) != Some(b"CAR4".as_slice()) {
        return Err(Error("not a CAR4 file".into()));
    }
    let size = super::mdls::u32at(d, 8)? as usize;
    if size != d.len() {
        return Err(Error(format!("CAR4 size word {size}, file {}", d.len())));
    }
    let table: Vec<(usize, usize)> = (0..10)
        .map(|i| Ok((i, super::mdls::u32at(d, 0x10 + 4 * i)? as usize)))
        .collect::<Result<_, Error>>()?;
    let mut starts: Vec<usize> = table.iter().map(|x| x.1).filter(|&o| o != 0).collect();
    starts.push(d.len());
    starts.sort_unstable();
    starts.dedup();
    Ok(table
        .iter()
        .filter(|x| x.1 != 0 && x.1 < d.len())
        .map(|&(slot, o)| {
            let end = starts[starts.partition_point(|&s| s <= o)];
            let mut tag = [0u8; 4];
            if let Some(t) = d.get(o..o + 4) {
                tag.copy_from_slice(t);
            }
            (slot, o, end - o, tag)
        })
        .collect())
}

/// Pictures decoded once per (model set, texture set, texture).
#[derive(Default)]
struct Pics {
    cache: HashMap<(usize, usize, usize), Option<Picture>>,
}

impl Pics {
    fn get(&mut self, set_id: usize, set: &Set, s: usize, t: usize) -> Option<Picture> {
        self.cache
            .entry((set_id, s, t))
            .or_insert_with(|| set.picture(s, t))
            .clone()
    }
}

/// A model set with its identity for the picture cache.
#[derive(Clone, Copy)]
struct SetRef<'a> {
    id: usize,
    set: &'a Set,
}

/// The files written: (kind, paint, set, texture) -> (file, has clear texels, has partly clear ones).
type TexFile = (usize, bool, bool);

/// A material's key: (file, lit, brake state, look, lowest kept picture alpha, where its set's lighting materials start).
type MatKey = (Option<usize>, bool, Option<Cond>, Look, u8, u8);

/// Where each model set's lighting materials start in the car's one table: the body's, the rims', the front and the
/// rear tires'. Each set counts its own from 0 (most tires take a quarter of the ambient light where a body takes all).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LitBases {
    rim: u8,
    tires: [u8; 2],
}

impl LitBases {
    fn of(self, kind: char) -> u8 {
        match kind {
            'w' => self.rim,
            'f' => self.tires[0],
            'r' => self.tires[1],
            _ => 0,
        }
    }
}

/// A car's lighting materials: its sets' tables in one, and where each starts (an error when a drawing material could
/// not name them all).
fn lit_sets(car4_file: &[u8], secs: &[Section]) -> Result<(Vec<LitMaterial>, LitBases), Error> {
    let many = || Error("too many lighting materials".into());
    let mut table = Vec::new();
    let mut starts = [0u8; 4];
    for (start, slot) in starts.iter_mut().zip([2, 4, 7, 8]) {
        *start = u8::try_from(table.len()).map_err(|_| many())?;
        let set = secs.iter().find(|s| s.0 == slot && &s.3 == b"MDLS");
        if let Some(d) = set.and_then(|s| car4_file.get(s.1..s.1 + s.2)) {
            table.extend(super::mdls::lit_materials(d)?);
        }
    }
    if table.len() > usize::from(u8::MAX) {
        return Err(many());
    }
    Ok((table, LitBases { rim: starts[1], tires: [starts[2], starts[3]] }))
}

/// A car file's lighting materials, as its drawing materials name them ([`VMat::lit_material`]).
pub fn lit_table(car4_file: &[u8]) -> Result<Vec<LitMaterial>, Error> {
    Ok(lit_sets(car4_file, &car4(car4_file)?)?.0)
}

struct Builder {
    v: View,
    pics: Pics,
    files: BTreeMap<(char, usize, usize, usize), TexFile>,
    /// Per file: its texture's wrap ([`super::mdls::clamp_wrap`]).
    file_wrap: HashMap<usize, [Wrap; 2]>,
    mats: HashMap<MatKey, usize>,
    lit: LitBases,
    clear: usize,
    white: usize,
}

/// A part drawn only in one state of the car: while not braking, or while braking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Cond {
    UnlessBrake,
    WhenBrake,
}

impl Builder {
    fn file(&mut self, kind: char, paint: usize, set: SetRef, s: usize, t: usize) -> Option<TexFile> {
        if let Some(f) = self.files.get(&(kind, paint, s, t)) {
            return Some(*f);
        }
        let p = self.pics.get(set.id, set.set, s, t)?;
        let name = format!("{kind}{s}_t{:03}_p{paint}", t + 1);
        let v = (self.v.files.len(), p.clear > 0, p.partial > p.clear && p.partial > 0);
        self.v.files.push(File { name, pic: p });
        self.file_wrap.insert(v.0, set.set.wrap(s, t));
        self.files.insert((kind, paint, s, t), v);
        Some(v)
    }

    fn texture_of(&mut self, file: usize) -> usize {
        self.v.images.push(file);
        self.v.images.len() - 1
    }

    /// The material of a file drawn with `look`; `keep` is the lowest picture alpha the batch's GS alpha test keeps
    /// (`GsState::keep_min`): an opaque material is cut there when its picture has texels under it, else drawn
    /// whole. (The texel alpha of an opaque GT4 body is mostly the reflection weight the sheen pass reads, not
    /// coverage: the body paint is drawn under GREATER 0, so only alpha 0 is cut.)
    fn material(
        &mut self,
        kind: char,
        file: Option<TexFile>,
        lit: bool,
        cond: Option<Cond>,
        look: Look,
        keep: u8,
    ) -> usize {
        let keep = if look == Look::Opaque { keep } else { 0 };
        let key = (file.map(|f| f.0), lit, cond, look, keep, self.lit.of(kind));
        if let Some(&m) = self.mats.get(&key) {
            return m;
        }
        let cut = keep > 0
            && file.is_some_and(|f| (f.1 || f.2) && self.v.files[f.0].pic.rgba.chunks_exact(4).any(|p| p[3] < keep));
        // the brake-state parts swap in a clear 1 x 1 picture, cut at the lowest test
        let cutoff = (f32::from(keep.max(1)) - 0.5) / 255.0;
        let alpha = match look {
            Look::Blend => Alpha::Blend {
                mode: Blend::Alpha,
                stp: false,
            },
            Look::Add => Alpha::Blend {
                mode: Blend::Add,
                stp: false,
            },
            Look::Opaque if cut || cond.is_some() => Alpha::Clip { cutoff },
            Look::Opaque => Alpha::Opaque,
        };
        let suffix = if look == Look::Opaque {
            String::new()
        } else {
            format!(":{}", look.name())
        };
        let stem = file.map(|f| self.v.files[f.0].name.clone());
        let m = if let Some(c) = cond {
            let real = match file {
                Some(f) => self.texture_of(f.0),
                None => self.texture_of(self.white),
            };
            let clear = self.texture_of(self.clear);
            let (base, alt) = match c {
                Cond::UnlessBrake => (real, clear),
                Cond::WhenBrake => (clear, real),
            };
            let state = if c == Cond::WhenBrake { "brake_on" } else { "brake_off" };
            VMat::new(
                format!("gt4:{}:{state}{suffix}", stem.as_deref().unwrap_or("plain")),
                Some(base),
                Some(alt),
                alpha,
            )
        } else {
            match file {
                Some(f) => {
                    let ti = self.texture_of(f.0);
                    VMat::new(
                        format!("gt4:{}{suffix}", stem.unwrap_or_default()),
                        Some(ti),
                        None,
                        alpha,
                    )
                }
                None => VMat::new(format!("gt4:plain{suffix}"), None, None, alpha),
            }
        };
        let mut m = m;
        m.wrap = file.and_then(|f| self.file_wrap.get(&f.0)).copied().unwrap_or(m.wrap);
        m.when = cond.map(|c| SwitchCase {
            var: VAR_BRAKE,
            case: u8::from(c == Cond::WhenBrake),
        });
        m.texels = file.map(|f| {
            let p = &self.v.files[f.0].pic;
            let (lo, hi) = p
                .rgba
                .chunks_exact(4)
                .fold((255u8, 0u8), |(lo, hi), x| (lo.min(x[3]), hi.max(x[3])));
            TexelAlpha {
                min: lo,
                max: hi,
                clear: p.clear as u32,
                partial: p.partial as u32,
            }
        });
        self.v.materials.push(m);
        let id = self.v.materials.len() - 1;
        self.mats.insert(key, id);
        id
    }

    /// Primitives (one per texture, lighting and look) of a list of batches, and the batches they leave out (a pass
    /// with no look: the sheen and its masks). `paints`: the painted copies of the same set (variants).
    #[allow(clippy::too_many_arguments)]
    fn prims(
        &mut self,
        kind: char,
        set: SetRef,
        paints: &[SetRef],
        batches: &[Tagged],
        xf: &dyn Fn([f32; 3]) -> [f32; 3],
        nf: &dyn Fn([f32; 3]) -> [f32; 3],
        cond: Option<Cond>,
    ) -> (Vec<Prim>, Vec<Tagged>) {
        type Key = (Option<(usize, usize)>, bool, Look, u8);
        let mut by: BTreeMap<Key, Prim> = BTreeMap::new();
        let mut left = Vec::new();
        for (b, s, at) in batches {
            let Some(look) = b.look() else {
                if !b.tris.is_empty() {
                    left.push((b.clone(), *s, *at));
                }
                continue;
            };
            if b.tris.is_empty() {
                continue;
            }
            let key = s.and_then(|s| {
                b.texture()
                    .filter(|&t| set.set.tex.get(s).is_some_and(|x| t < x.entries.len()))
                    .map(|t| (s, t))
            });
            let lit = b.verts.iter().any(|v| v.n.is_some());
            // (look, keep) per primitive the batch goes into: a blend under a full-alpha test with depth writes is
            // opaque where its texels pass, plus a blended copy for the partly clear texels that fail into color
            let state = native(b, set.set, *s);
            let split = b.full_split().is_some();
            let looks: Vec<(Look, u8)> = match b.full_split() {
                Some(sp) => {
                    let partly = sp.fail_blends
                        && key.is_some_and(|(s, t)| {
                            self.pics
                                .get(set.id, set.set, s, t)
                                .is_some_and(|p| p.rgba.chunks_exact(4).any(|x| x[3] > 0 && x[3] < sp.keep))
                        });
                    let mut v = vec![(Look::Opaque, sp.keep)];
                    if partly {
                        v.push((Look::Blend, 0));
                    }
                    v
                }
                None => vec![(look, b.gs.keep_min())],
            };
            // a mirroring transform reverses the winding: swap two corners back
            let flip = {
                let (o, x) = (xf([0.0; 3]), xf([1.0, 0.0, 0.0]));
                (x[0] - o[0]) < 0.0
            };
            // the batch's lighting material (texture word bits 9..15, 1-based; 0 none)
            let lm = ((b.tex >> 9) & 0x7F) as u8;
            let of_car = lm.checked_add(self.lit.of(kind)).filter(|_| lm > 0);
            for (k, (look, keep)) in looks.into_iter().enumerate() {
                let pr = by.entry((key, lit, look, keep)).or_default();
                if let Some(k) = of_car.filter(|_| lit) {
                    *pr.lit_votes.entry(k).or_default() += b.tris.len() as u32;
                }
                pr.runs.push(Run {
                    tris: b.tris.len() as u32,
                    state,
                    at: *at,
                    part: match (split, k) {
                        (false, _) => TexelPart::Whole,
                        (true, 0) => TexelPart::Passing,
                        (true, _) => TexelPart::Failing,
                    },
                });
                let base = pr.pos.len() as u32;
                for v in &b.verts {
                    pr.pos.push(xf(v.p));
                    if let Some(n) = v.n {
                        pr.nrm.push(nf(n));
                    }
                    if let Some(c) = v.c {
                        pr.col.push(look.color(c));
                    }
                    pr.uv.push(v.uv);
                }
                for t in &b.tris {
                    let t = if flip { [t[1], t[0], t[2]] } else { *t };
                    pr.idx.extend(t.iter().map(|&i| base + i));
                }
            }
        }
        let mut out = Vec::new();
        for ((key, lit, look, keep), mut pr) in by {
            if !lit || pr.nrm.len() != pr.pos.len() {
                pr.nrm.clear();
            }
            if pr.col.len() != pr.pos.len() {
                pr.col.clear();
            }
            match key {
                Some((s, t)) => {
                    let f = self.file(kind, 0, set, s, t);
                    pr.material = self.material(kind, f, lit, cond, look, keep);
                    let base_pic = self.pics.get(set.id, set.set, s, t).map(|p| p.rgba);
                    for (k, ps) in paints.iter().enumerate() {
                        let pic = self.pics.get(ps.id, ps.set, s, t).map(|p| p.rgba);
                        // (paint 0's file has the base's key: a changed picture of paint 0 reads the base's file)
                        let f = if pic == base_pic {
                            f
                        } else {
                            self.file(kind, k, *ps, s, t)
                        };
                        let m = self.material(kind, f, lit, cond, look, keep);
                        pr.variants.push((k, m));
                    }
                }
                None => pr.material = self.material(kind, None, lit, cond, look, keep),
            }
            let ms: Vec<usize> = std::iter::once(pr.material)
                .chain(pr.variants.iter().map(|v| v.1))
                .collect();
            for m in ms {
                for (&k, &n) in &pr.lit_votes {
                    *self.v.materials[m].lit_votes.entry(k).or_default() += n;
                }
            }
            out.push(pr);
        }
        (out, left)
    }

    /// Primitives of the batches the shared drawing leaves out, by role ([`left_out_role`]): each role's batches
    /// grouped by texture and lighting, drawn as the GS state says without frame alpha (the hull and the sheen
    /// blended, the masks opaque); no paint variants.
    #[allow(clippy::too_many_arguments)]
    fn extra_prims(
        &mut self,
        kind: char,
        set: SetRef,
        batches: &[Tagged],
        xf: &dyn Fn([f32; 3]) -> [f32; 3],
        nf: &dyn Fn([f32; 3]) -> [f32; 3],
        cond: Option<Cond>,
    ) -> Vec<(PartRole, Prim)> {
        let mut by: BTreeMap<ExtraKey, (PartRole, Prim)> = BTreeMap::new();
        let flip = {
            let (o, x) = (xf([0.0; 3]), xf([1.0, 0.0, 0.0]));
            (x[0] - o[0]) < 0.0
        };
        for (b, s, at) in batches {
            if b.tris.is_empty() {
                continue;
            }
            let role = left_out_role(b);
            let rank = match role {
                PartRole::LightShadowHull => 0,
                PartRole::Sheen => 1,
                PartRole::Mask => 2,
                _ => 3,
            };
            let key = s.and_then(|s| {
                b.texture()
                    .filter(|&t| set.set.tex.get(s).is_some_and(|x| t < x.entries.len()))
                    .map(|t| (s, t))
            });
            let lit = b.verts.iter().any(|v| v.n.is_some());
            let look = if role == PartRole::Mask {
                Look::Opaque
            } else {
                Look::Blend
            };
            let (_, pr) = by.entry((rank, key, lit)).or_insert_with(|| (role, Prim::default()));
            pr.runs.push(Run {
                tris: b.tris.len() as u32,
                state: native(b, set.set, *s),
                at: *at,
                part: TexelPart::Whole,
            });
            let base = pr.pos.len() as u32;
            for v in &b.verts {
                pr.pos.push(xf(v.p));
                if let Some(n) = v.n {
                    pr.nrm.push(nf(n));
                }
                if let Some(c) = v.c {
                    pr.col.push(look.color(c));
                }
                pr.uv.push(v.uv);
            }
            for t in &b.tris {
                let t = if flip { [t[1], t[0], t[2]] } else { *t };
                pr.idx.extend(t.iter().map(|&i| base + i));
            }
        }
        let mut out = Vec::new();
        for ((_, key, lit), (role, mut pr)) in by {
            if !lit || pr.nrm.len() != pr.pos.len() {
                pr.nrm.clear();
            }
            if pr.col.len() != pr.pos.len() {
                pr.col.clear();
            }
            let look = if role == PartRole::Mask {
                Look::Opaque
            } else {
                Look::Blend
            };
            let f = key.and_then(|(s, t)| self.file(kind, 0, set, s, t));
            pr.material = self.material(kind, f, lit, cond, look, 0);
            out.push((role, pr));
        }
        out
    }

    fn mesh(&mut self, name: &str, prims: Vec<Prim>) -> usize {
        self.v.meshes.push(VMesh {
            name: name.into(),
            prims: prims.into_iter().filter(|p| !p.idx.is_empty()).collect(),
        });
        self.v.meshes.len() - 1
    }

    fn node(&mut self, n: VNode) -> usize {
        self.v.nodes.push(n);
        self.v.nodes.len() - 1
    }
}

/// The draws of VM blocks (case 0 of [`VM_VARS`] and not case 1): the shapes GT4's VM places at each wheel, which a
/// walk without the VM lays at the car's origin (every shape of the block's scope).
pub fn vm_origin_draws(set: &Set, model: usize, lod: u8, picks: &Picks) -> Result<Vec<Draw>, Error> {
    let (d0, _) = walk::model_draws(set, model, lod, picks)?;
    let mut p1 = picks.clone();
    for v in VM_VARS {
        p1.insert(v, 1);
    }
    let (d1, _) = walk::model_draws(set, model, lod, &p1)?;
    let mut out = Vec::new();
    for d in d0.into_iter().filter(|d| !d1.contains(d)) {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    Ok(out)
}

/// [`vm_origin_draws`] split by wheel: element k holds what case 0 of `VM_VARS[k]` draws with the other three blocks
/// in case 1.
fn vm_wheel_draws(set: &Set, model: usize, lod: u8, picks: &Picks) -> Result<[Vec<Draw>; 4], Error> {
    let origin = vm_origin_draws(set, model, lod, picks)?;
    let mut out: [Vec<Draw>; 4] = Default::default();
    let mut all1 = picks.clone();
    for v in VM_VARS {
        all1.insert(v, 1);
    }
    let (d1, _) = walk::model_draws(set, model, lod, &all1)?;
    for (k, &v) in VM_VARS.iter().enumerate() {
        let mut p = all1.clone();
        p.insert(v, 0);
        let (dk, _) = walk::model_draws(set, model, lod, &p)?;
        for d in dk.into_iter().filter(|d| !d1.contains(d) && origin.contains(d)) {
            if !out[k].contains(&d) {
                out[k].push(d);
            }
        }
    }
    Ok(out)
}

/// The switch cases of wheel `k`'s VM block walk ([`vm_wheel_draws_at`]): every VM variable at case 1 but wheel
/// `k`'s at case 0.
pub fn vm_cases(k: usize) -> Vec<SwitchCase> {
    VM_VARS
        .iter()
        .enumerate()
        .map(|(j, &var)| SwitchCase {
            var,
            case: u8::from(j != k),
        })
        .collect()
}

/// [`vm_wheel_draws`] with each draw's place in its wheel's walk (the walk with [`vm_cases`]).
fn vm_wheel_draws_at(set: &Set, model: usize, lod: u8, picks: &Picks) -> Result<[Vec<(u32, Draw)>; 4], Error> {
    let want = vm_wheel_draws(set, model, lod, picks)?;
    let mut out: [Vec<(u32, Draw)>; 4] = Default::default();
    for (k, w) in want.iter().enumerate() {
        let mut p = picks.clone();
        for c in vm_cases(k) {
            p.insert(c.var, c.case);
        }
        let (dk, _) = walk::model_draws(set, model, lod, &p)?;
        for d in w {
            let i = dk
                .iter()
                .position(|x| x == d)
                .ok_or_else(|| Error("a VM block draw not in its wheel's walk".into()))?;
            out[k].push((i as u32, d.clone()));
        }
    }
    Ok(out)
}

fn bounds(batches: &[Tagged]) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for (b, _, _) in batches {
        for v in &b.verts {
            for k in 0..3 {
                lo[k] = lo[k].min(v.p[k]);
                hi[k] = hi[k].max(v.p[k]);
            }
        }
    }
    (lo, hi)
}

/// A builder with the car export's two stand-in pictures (clear, white) as files 0 and 1.
fn builder() -> Builder {
    let mut g = Builder {
        v: View::default(),
        pics: Pics::default(),
        files: BTreeMap::new(),
        file_wrap: HashMap::new(),
        mats: HashMap::new(),
        lit: LitBases::default(),
        clear: 0,
        white: 1,
    };
    let one = |rgba: [u8; 4]| Picture {
        w: 1,
        h: 1,
        rgba: rgba.to_vec(),
        clear: 0,
        partial: 0,
    };
    g.v.files.push(File {
        name: "clear".into(),
        pic: one([0, 0, 0, 0]),
    });
    g.v.files.push(File {
        name: "white".into(),
        pic: one([255, 255, 255, 255]),
    });
    g
}

/// One model set as a view: each model's draws (a shape
/// drawn with the same texture set once in the set) as one mesh and node, `<prefix><model>`, with extras
/// `{"gt4_model":<model>}`, under a root node named `name`; every material double sided when `double_sided`, except
/// (GT4CULL, a course's sky and look sets) the faces of shapes GT4's programs draw with one face culled
/// ([`super::cull`]): those go to single-sided copies of their materials (`<name>#C`), a front-culled shape's
/// winding turned round.
pub fn mdls_view(set: &Set, name: &str, prefix: &str, double_sided: bool) -> Result<View, Error> {
    let mut g = builder();
    let r = SetRef {
        id: usize::MAX - 4,
        set,
    };
    let id = |p: [f32; 3]| p;
    let mut kids = Vec::new();
    let mut done = std::collections::HashSet::new();
    let rules = if double_sided {
        super::cull::shape_rules(set)
    } else {
        Vec::new()
    };
    // (mesh, primitive) of the single-sided faces
    let mut singles: Vec<(usize, usize)> = Vec::new();
    for model in 0..usize::from(set.m.models) {
        let (draws, _) = walk::model_draws(set, model, 0, &Picks::new())?;
        let draws: Vec<(u32, Draw)> = numbered(draws)
            .into_iter()
            .filter(|(_, d)| done.insert((d.shape, d.set)))
            .collect();
        if draws.is_empty() {
            continue;
        }
        // the draws by their shape's rule: both sides (or no rule), back culled, front culled
        let rule = |d: &Draw| rules.get(usize::from(d.shape)).copied().flatten();
        let mut ps = Vec::new();
        let mut single_at = Vec::new();
        for want in [None, Some(Cull::Back), Some(Cull::Front)] {
            let group: Vec<(u32, Draw)> = draws
                .iter()
                .filter(|(_, d)| match want {
                    None => !rule(d).is_some_and(Cull::single),
                    w => rule(d) == w,
                })
                .cloned()
                .collect();
            if group.is_empty() {
                continue;
            }
            let bs = tagged(set, model, &group)?;
            let (mut gp, _) = g.prims('c', r, &[], &bs, &id, &id, None);
            gp.retain(|p| !p.idx.is_empty());
            if want == Some(Cull::Front) {
                for p in &mut gp {
                    for t in p.idx.chunks_exact_mut(3) {
                        t.swap(1, 2);
                    }
                }
            }
            if want.is_some() {
                single_at.extend(ps.len()..ps.len() + gp.len());
            }
            ps.extend(gp);
        }
        let mi = g.mesh(&format!("{prefix}{model}"), ps);
        singles.extend(single_at.into_iter().map(|k| (mi, k)));
        kids.push(g.node(VNode {
            name: format!("{prefix}{model}"),
            mesh: Some(mi),
            extras: format!("{{\"gt4_model\":{model}}}"),
            ..VNode::default()
        }));
    }
    if double_sided {
        for m in &mut g.v.materials {
            m.double_sided = true;
        }
        // the culled shapes' faces on single-sided copies
        let mut copies: HashMap<usize, usize> = HashMap::new();
        for (mi, k) in singles {
            let Some(old) = g.v.meshes[mi].prims.get(k).map(|p| p.material) else {
                continue;
            };
            let c = *copies.entry(old).or_insert_with(|| {
                let mut m = g.v.materials[old].clone();
                m.name.push_str("#C");
                m.double_sided = false;
                g.v.materials.push(m);
                g.v.materials.len() - 1
            });
            g.v.meshes[mi].prims[k].material = c;
        }
    }
    let root = g.node(VNode {
        name: name.into(),
        children: kids,
        ..VNode::default()
    });
    g.v.root = root;
    Ok(g.v)
}

/// Builds a car's view (`name`: `day` or `night`, as the root node names it).
pub fn build(input: &CarIn, name: &str) -> Result<View, Error> {
    let secs = car4(input.car4)?;
    let sec = |slot: usize| {
        secs.iter()
            .find(|s| s.0 == slot && &s.3 == b"MDLS")
            .and_then(|s| input.car4.get(s.1..s.1 + s.2))
            .map(<[u8]>::to_vec)
    };
    let body = Set::car_body(sec(2).ok_or_else(|| Error("CAR4 without a body (slot 2)".into()))?)?;
    let paint_sets: Vec<Set> = match input.pat {
        Some(p) => {
            let pat = walk::pat0(p)?;
            (0..usize::from(pat.paints))
                .map(|k| Set::new(pat.apply(&body.bytes, k)?))
                .collect::<Result<_, _>>()?
        }
        None => Vec::new(),
    };
    let b = SetRef {
        id: usize::MAX,
        set: &body,
    };
    let paints: Vec<SetRef> = paint_sets
        .iter()
        .enumerate()
        .map(|(id, set)| SetRef { id, set })
        .collect();
    let mut g = builder();
    g.lit = lit_sets(input.car4, &secs)?.1;
    // the passes the view leaves out, as a view of their own: its nodes mirror the main view's
    let mut gx = builder();
    let mut xkids = Vec::new();
    g.v.variants = (0..paints.len()).map(|k| format!("paint {k} (?)")).collect();
    let id = |p: [f32; 3]| p;
    let lift = input.lift + 0.0;
    let up = move |p: [f32; 3]| [p[0], p[1] + lift, p[2]];
    let mut kids = Vec::new();
    let mut lod0_box = ([0f32; 3], [0f32; 3]);
    let part = |role: PartRole, source: u8, cases: Vec<SwitchCase>| {
        Some(PartFacts {
            role,
            source: Some(source),
            cases,
        })
    };
    for lod in 0..3u8 {
        let mut ps = Vec::new();
        let mut xps: Vec<(PartRole, Prim)> = Vec::new();
        let mut ops: Vec<(u8, LodSeen)> = Vec::new();
        for model in [0usize, 1] {
            if model >= usize::from(body.m.models) {
                continue;
            }
            for o in walk::model_lods(&body, model, lod, &input.picks)? {
                if !ops.iter().any(|x| x.0 == model as u8 && x.1.at == o.at) {
                    ops.push((model as u8, o));
                }
            }
            let (draws, sw) = walk::model_draws(&body, model, lod, &input.picks)?;
            let vm_out = vm_origin_draws(&body, model, lod, &input.picks)?;
            let draws: Vec<(u32, Draw)> = numbered(draws).into_iter().filter(|d| !vm_out.contains(&d.1)).collect();
            let layer = !input.picks.contains_key(&VAR_BRAKE) && sw.iter().any(|s| s.0 == VAR_BRAKE);
            for s in sw {
                if !g.v.switches.contains(&(model, s.0, s.1)) {
                    g.v.switches.push((model, s.0, s.1));
                }
            }
            let (common, off, on) = if layer {
                let mut p1 = input.picks.clone();
                p1.insert(VAR_BRAKE, 1);
                let (lit_draws, _) = walk::model_draws(&body, model, lod, &p1)?;
                let lit_draws: Vec<(u32, Draw)> = numbered(lit_draws)
                    .into_iter()
                    .filter(|d| !vm_out.contains(&d.1))
                    .collect();
                let has = |v: &[(u32, Draw)], d: &Draw| v.iter().any(|x| x.1 == *d);
                let common: Vec<(u32, Draw)> = draws.iter().filter(|d| has(&lit_draws, &d.1)).cloned().collect();
                let off: Vec<(u32, Draw)> = draws.iter().filter(|d| !has(&lit_draws, &d.1)).cloned().collect();
                let on: Vec<(u32, Draw)> = lit_draws.iter().filter(|d| !has(&draws, &d.1)).cloned().collect();
                (common, off, on)
            } else {
                (draws.clone(), Vec::new(), Vec::new())
            };
            // the light-shadow hull (model 1) is left out of the body levels, as legacy did (kept in the extra view)
            let body_only = |bs: Vec<Tagged>| -> (Vec<Tagged>, Vec<Tagged>) {
                bs.into_iter().partition(|(b, _, _)| !b.is_light_shadow())
            };
            let (bs, mut left) = body_only(tagged(&body, model, &common)?);
            if lod == 0 && model == 0 {
                lod0_box = bounds(&tagged(&body, model, &draws)?);
            }
            let (p, l) = g.prims('b', b, &paints, &bs, &up, &id, None);
            ps.extend(p);
            left.extend(l);
            xps.extend(gx.extra_prims('b', b, &left, &up, &id, None));
            for (part, cond) in [(&off, Cond::UnlessBrake), (&on, Cond::WhenBrake)] {
                if part.is_empty() {
                    continue;
                }
                let (bs, mut left) = body_only(tagged(&body, model, part)?);
                let (p, l) = g.prims('b', b, &paints, &bs, &up, &id, Some(cond));
                ps.extend(p);
                left.extend(l);
                xps.extend(gx.extra_prims('b', b, &left, &up, &id, Some(cond)));
            }
        }
        g.v.lod_ops.push(ops);
        let mi = g.mesh(&format!("lod{lod}"), ps);
        kids.push(g.node(VNode {
            name: format!("lod{lod}"),
            mesh: Some(mi),
            extras: format!("{{\"source_lod\":{lod}}}"),
            part: part(PartRole::Body, 2, Vec::new()),
            ..VNode::default()
        }));
        for (role, ps) in by_role(xps) {
            let name = format!("lod{lod} {}", role_name(role));
            let mi = gx.mesh(&name, ps);
            xkids.push(gx.node(VNode {
                name,
                mesh: Some(mi),
                extras: format!("{{\"source_lod\":{lod}}}"),
                part: part(role, 2, Vec::new()),
                ..VNode::default()
            }));
        }
    }
    if body.m.models > 2 {
        let (draws, _) = walk::model_draws(&body, 2, 0, &input.picks)?;
        let bs = tagged(&body, 2, &numbered(draws))?;
        let flat = |p: [f32; 3]| [p[0], 0.005, p[2]];
        let (ps, left) = g.prims('b', b, &[], &bs, &flat, &id, None);
        let mi = g.mesh("shadow", ps);
        kids.push(g.node(VNode {
            name: "shadow".into(),
            mesh: Some(mi),
            part: part(PartRole::ContactShadow, 2, Vec::new()),
            ..VNode::default()
        }));
        for (role, ps) in by_role(gx.extra_prims('b', b, &left, &flat, &id, None)) {
            let name = format!("shadow {}", role_name(role));
            let mi = gx.mesh(&name, ps);
            xkids.push(gx.node(VNode {
                name,
                mesh: Some(mi),
                part: part(role, 2, Vec::new()),
                ..VNode::default()
            }));
        }
    }
    let vm_blocks = vm_wheel_draws_at(&body, 0, 0, &input.picks)?;
    if let (Some((fr, rr)), Some(wb), Some(t7), Some(t8)) = (input.axles, sec(4), sec(7), sec(8)) {
        let wheel = Set::new(wb)?;
        let tires = [Set::new(t7)?, Set::new(t8)?];
        let wheel_ref = SetRef {
            id: usize::MAX - 1,
            set: &wheel,
        };
        let tire_refs = [
            SetRef {
                id: usize::MAX - 2,
                set: &tires[0],
            },
            SetRef {
                id: usize::MAX - 3,
                set: &tires[1],
            },
        ];
        let mut wk = Vec::new();
        let mut xwk = Vec::new();
        let places = [
            ("front_left", fr, true),
            ("front_right", fr, false),
            ("rear_left", rr, true),
            ("rear_right", rr, false),
        ];
        for (k, (place, a, left)) in places.into_iter().enumerate() {
            let model = k.min(
                usize::from(wheel.m.models)
                    .checked_sub(1)
                    .ok_or_else(|| Error("wheel set without models".into()))?,
            );
            let (draws, _) = walk::model_draws(&wheel, model, 0, &Picks::new())?;
            let mut bs = tagged(&wheel, model, &numbered(draws))?;
            // the rim face reads set 3 (the face at rest), lifted 0.01 outward
            let faces = face_batches(&wheel, &bs);
            for ((bt, s, _), face) in bs.iter_mut().zip(faces) {
                if face && wheel.tex.len() > 3 {
                    *s = Some(3);
                    for v in &mut bt.verts {
                        v.p[0] -= 0.01;
                    }
                }
            }
            // every wheel's parts in the right wheel's frame (the unit wheel faces -x: mirrored for all four), moved
            // out so the tire's middle is on the hub
            let tire = tire_refs[k / 2];
            let tire_slot = if k < 2 { 7 } else { 8 };
            let (tdraws, _) = walk::model_draws(tire.set, 0, 0, &Picks::new())?;
            let tbs = tagged(tire.set, 0, &numbered(tdraws))?;
            let (r, w) = (a.radius / UNIT_TIRE_RADIUS, a.width);
            let sx = -1.0f32;
            let hub = wheels::hub_x(&a, input.rule);
            let dx = wheels::outward(tbs.iter().map(|t| &t.0), |x| x * w * sx, input.rule);
            let s = a.rim_radius;
            let xf = move |p: [f32; 3]| [p[0] * s * sx + dx, p[1] * s, p[2] * s];
            let nf = move |n: [f32; 3]| [n[0] * sx, n[1], n[2]];
            let (rp, rl) = g.prims('w', wheel_ref, &[], &bs, &xf, &nf, None);
            let mut xparts: Vec<(String, PartFacts, Vec<Prim>)> = Vec::new();
            for (role, ps) in by_role(gx.extra_prims('w', wheel_ref, &rl, &xf, &nf, None)) {
                xparts.push((
                    format!("rim {}", role_name(role)),
                    PartFacts {
                        role,
                        source: Some(4),
                        cases: Vec::new(),
                    },
                    ps,
                ));
            }
            let txf = move |p: [f32; 3]| [p[0] * w * sx + dx, p[1] * r, p[2] * r];
            let tkind = if k < 2 { 'f' } else { 'r' };
            let (tp, tl) = g.prims(tkind, tire, &[], &tbs, &txf, &nf, None);
            for (role, ps) in by_role(gx.extra_prims(tkind, tire, &tl, &txf, &nf, None)) {
                xparts.push((
                    format!("tire {}", role_name(role)),
                    PartFacts {
                        role,
                        source: Some(tire_slot),
                        cases: Vec::new(),
                    },
                    ps,
                ));
            }
            let rim = g.mesh("rim", rp);
            let tm = g.mesh("tire", tp);
            let rn = g.node(VNode {
                name: "rim".into(),
                mesh: Some(rim),
                part: part(PartRole::Rim, 4, Vec::new()),
                ..VNode::default()
            });
            let tn = g.node(VNode {
                name: "tire".into(),
                mesh: Some(tm),
                part: part(PartRole::Tire, tire_slot, Vec::new()),
                ..VNode::default()
            });
            let mut children = vec![rn, tn];
            if !vm_blocks[k].is_empty() {
                let bs = tagged(&body, 0, &vm_blocks[k])?;
                let n: usize = bs.iter().map(|(b, _, _)| b.verts.len()).sum();
                let mx = bs
                    .iter()
                    .flat_map(|(b, _, _)| b.verts.iter().map(|v| v.p[0]))
                    .sum::<f32>()
                    / n.max(1) as f32;
                let bx = if mx > 0.0 { -1.0f32 } else { 1.0 };
                let xf = move |p: [f32; 3]| [p[0] * bx + dx, p[1], p[2]];
                let nf = move |n: [f32; 3]| [n[0] * bx, n[1], n[2]];
                let (glow, plain): (Vec<_>, Vec<_>) = bs.into_iter().partition(|(b, _, _)| b.look() == Some(Look::Add));
                for (name, role, bs) in [
                    ("brake", PartRole::Brake, plain),
                    ("brake_glow", PartRole::BrakeGlow, glow),
                ] {
                    if bs.is_empty() {
                        continue;
                    }
                    let (bp, bl) = g.prims('b', b, &[], &bs, &xf, &nf, None);
                    for (xrole, ps) in by_role(gx.extra_prims('b', b, &bl, &xf, &nf, None)) {
                        xparts.push((
                            format!("{name} {}", role_name(xrole)),
                            PartFacts {
                                role: xrole,
                                source: Some(2),
                                cases: vm_cases(k),
                            },
                            ps,
                        ));
                    }
                    if !bp.is_empty() {
                        let bm = g.mesh(name, bp);
                        children.push(g.node(VNode {
                            name: name.into(),
                            mesh: Some(bm),
                            part: part(role, 2, vm_cases(k)),
                            ..VNode::default()
                        }));
                    }
                }
            }
            let x = if left { -hub } else { hub };
            let translation = Some([f64::from(x), f64::from(a.radius + 0.0), f64::from(a.z)]);
            let scale = left.then_some([-1.0, 1.0, 1.0]);
            wk.push(g.node(VNode {
                name: format!("wheel_{k}_{place}"),
                children,
                translation,
                scale,
                radius_m: Some(a.radius),
                ..VNode::default()
            }));
            if !xparts.is_empty() {
                let mut xc = Vec::new();
                for (name, pf, ps) in xparts {
                    let mi = gx.mesh(&name, ps);
                    xc.push(gx.node(VNode {
                        name,
                        mesh: Some(mi),
                        part: Some(pf),
                        ..VNode::default()
                    }));
                }
                xwk.push(gx.node(VNode {
                    name: format!("wheel_{k}_{place}"),
                    children: xc,
                    translation,
                    scale,
                    radius_m: Some(a.radius),
                    ..VNode::default()
                }));
            }
        }
        kids.push(g.node(VNode {
            name: "wheels".into(),
            children: wk,
            ..VNode::default()
        }));
        if !xwk.is_empty() {
            xkids.push(gx.node(VNode {
                name: "wheels".into(),
                children: xwk,
                ..VNode::default()
            }));
        }
    }
    let root = g.node(VNode {
        name: format!("car ({name})"),
        children: kids,
        ..VNode::default()
    });
    g.v.root = root;
    g.v.lod0_box = lod0_box;
    let xroot = gx.node(VNode {
        name: format!("car ({name}) left out"),
        children: xkids,
        ..VNode::default()
    });
    gx.v.root = xroot;
    g.v.extra = Some(Box::new(gx.v));
    Ok(g.v)
}

/// Extra primitives grouped by role, in role order (hull, sheen, mask, other).
fn by_role(xps: Vec<(PartRole, Prim)>) -> Vec<(PartRole, Vec<Prim>)> {
    let mut out: Vec<(PartRole, Vec<Prim>)> = Vec::new();
    for r in [
        PartRole::LightShadowHull,
        PartRole::Sheen,
        PartRole::Mask,
        PartRole::Other(0),
    ] {
        let ps: Vec<Prim> = xps.iter().filter(|x| x.0 == r).map(|x| x.1.clone()).collect();
        if !ps.is_empty() {
            out.push((r, ps));
        }
    }
    out
}
