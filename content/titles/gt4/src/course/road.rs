//! The course model's pieces sorted for drawing:
//!
//! * a **piece** is one batch of one shape as the course model draws it (LOD 0, every switch at case 0; a shape
//!   drawn with the same texture set twice counted once);
//! * a piece is **road** when at least [`MIN_ON`] of its area lies on RNW4 (an upward triangle whose center has an
//!   RNW4 triangle within [`TOL_Y`] under it) and some of it on a surface; its tag is the surface most of its area
//!   is on;
//! * **far copies**: GT4's course model holds near models and coarser copies of the same ground. Two models pair
//!   when more than half of the smaller one's upward area lies on the other; the far one has the smaller textures
//!   (texels, area weighted), or with equal textures fewer triangles per square meter. A far model keeps that role
//!   only when at least [`COPY_COVER`] of its own upward area lies on its near models; one that does not is a
//!   **lone** ground (drawn at every distance, a draw layer behind).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ovol::format::Error;

use super::rnw4::{Grid, Rnw4, area_normal, height_at};
use crate::draw::cull::{self, Cull};
use crate::draw::gs::Tex0;
use crate::draw::mdls::Set;
use crate::draw::walk::{self, Batch, Look, Picks};

/// How far a drawn triangle may lie from RNW4 and still be on it (meters).
pub const TOL_Y: f32 = 0.25;
/// The least share of a piece's area on RNW4 that makes it road.
pub const MIN_ON: f32 = 0.5;
/// The share that pairs a near and a far model.
pub const PAIR_SHARE: f32 = 0.5;
/// The least share of a far copy's upward area its near models must cover.
pub const COPY_COVER: f32 = 0.25;

/// One drawn piece.
#[derive(Clone, Debug)]
pub struct Piece {
    pub model: usize,
    /// The batch as drawn.
    pub batch: Batch,
    /// Its texture set and texture.
    pub set: Option<usize>,
    pub texture: Option<usize>,
    /// How it is drawn (None: a frame-buffer alpha pass, left out).
    pub look: Option<Look>,
    /// The program's depth write at the batch.
    pub zwrite: bool,
    pub tris: Vec<[[f32; 3]; 3]>,
    /// The surface most of its area is on (None: not road).
    pub tag: Option<u8>,
    /// How its shape's faces show as GT4's programs cull them ([`crate::draw::cull`]; None: no branch draws it).
    pub cull: Option<Cull>,
}

/// The course model's pieces, model by model in draw order.
pub fn pieces(set: &Set) -> Result<Vec<Piece>, Error> {
    let picks = Picks::new();
    let rules = cull::shape_rules(set);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for model in 0..usize::from(set.m.models) {
        let (draws, _) = walk::model_draws(set, model, 0, &picks)?;
        for d in draws {
            if !seen.insert((d.shape, d.set)) {
                continue;
            }
            for (b, s) in walk::draw_batches(set, std::slice::from_ref(&d))? {
                let tris: Vec<[[f32; 3]; 3]> = b.tris.iter().map(|t| t.map(|i| b.verts[i as usize].p)).collect();
                if tris.is_empty() {
                    continue;
                }
                out.push(Piece {
                    model,
                    set: s,
                    texture: b.texture(),
                    look: b.look(),
                    zwrite: b.gs.zwrite,
                    tris,
                    tag: None,
                    cull: rules.get(usize::from(d.shape)).copied().flatten(),
                    batch: b,
                });
            }
        }
    }
    Ok(out)
}

/// The installer's line on the course model's face culling (GT4CULL): its shapes by rule and its pieces' triangles
/// single sided (back culled, front culled with the winding turned) and two sided.
pub fn cull_note(set: &Set, pieces: &[Piece]) -> String {
    let rules = cull::shape_rules(set);
    let n = |c: Cull| rules.iter().filter(|r| **r == Some(c)).count();
    let mut tris = [0usize; 3];
    for p in pieces.iter().filter(|p| p.look.is_some()) {
        let k = match p.cull {
            Some(Cull::Back) => 0,
            Some(Cull::Front) => 1,
            _ => 2,
        };
        tris[k] += p.tris.len();
    }
    format!(
        "face culling: shapes back-culled {}, front-culled {}, both sides {}; triangles single sided {} + {} turned, two sided {}",
        n(Cull::Back),
        n(Cull::Front),
        n(Cull::Both),
        tris[0],
        tris[1],
        tris[2]
    )
}

fn center(t: &[[f32; 3]; 3]) -> [f32; 3] {
    std::array::from_fn(|a| (t[0][a] + t[1][a] + t[2][a]) / 3.0)
}

/// Tags each piece with its road surface.
pub fn tag(pieces: &mut [Piece], r: &Rnw4) {
    let rt: Vec<[[f32; 3]; 3]> = r.tris.iter().map(|t| r.tri_points(t)).collect();
    let grid = Grid::new(&rt, 8.0);
    for p in pieces.iter_mut() {
        let mut on = [0f32; 5];
        for t in &p.tris {
            let (a, n) = area_normal(t);
            let c = center(t);
            let mut best: Option<(f32, u32)> = None;
            if n[1].abs() > 0.5 {
                for &i in grid.near(c[0], c[2]) {
                    if let Some(h) = height_at(&rt[i as usize], c[0], c[2]) {
                        let dy = (h - c[1]).abs();
                        if dy <= TOL_Y && best.is_none_or(|b| dy < b.0) {
                            best = Some((dy, i));
                        }
                    }
                }
            }
            match best {
                Some((_, i)) => on[usize::from(r.tris[i as usize].kind()).min(4)] += a,
                None => on[4] += a,
            }
        }
        let total: f32 = on.iter().sum();
        let (k, best) = on[..4]
            .iter()
            .enumerate()
            .fold((0usize, 0f32), |acc, (k, &v)| if v > acc.1 { (k, v) } else { acc });
        let road: f32 = on[..4].iter().sum();
        if total > 0.0 && road / total >= MIN_ON && best > 0.0 {
            p.tag = Some(k as u8);
        }
    }
}

/// A piece's texture class: 0 opaque, 1 cut-out (some clear texels), 2 blended (partly clear), 3 no texture.
pub fn alpha_class(set: &Set, p: &Piece) -> u8 {
    match (p.set, p.texture) {
        (Some(s), Some(t)) => match set.picture(s, t) {
            Some(pic) if pic.partial > pic.clear && pic.partial > 0 => 2,
            Some(pic) if pic.clear > 0 => 1,
            Some(_) => 0,
            None => 3,
        },
        _ => 3,
    }
}

/// The model roles [`far_models`] finds.
#[derive(Clone, Debug, Default)]
pub struct Roles {
    /// The far copies (drawn from the near range out).
    pub far: BTreeSet<usize>,
    /// The near models of the far copies (drawn to the near range).
    pub near: BTreeSet<usize>,
    /// The grounds the other models stand on (every distance, a draw layer behind).
    pub lone: BTreeSet<usize>,
}

/// The far copies, their near models and the lone grounds.
pub fn far_models(set: &Set, pieces: &[Piece]) -> Roles {
    let mut vt = Vec::new();
    let mut owner = Vec::new();
    let mut area: BTreeMap<usize, (f32, usize)> = BTreeMap::new();
    let mut texels: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
    for p in pieces {
        let tx = match (p.set, p.texture) {
            (Some(s), Some(t)) => set.tex.get(s).and_then(|x| x.entries.get(t)).map(|&e| {
                let t0 = Tex0::of(e);
                f64::from(t0.tw * t0.th)
            }),
            _ => None,
        };
        for t in &p.tris {
            let (a, n) = area_normal(t);
            if n[1].abs() > 0.5 {
                vt.push(*t);
                owner.push(p.model);
                let e = area.entry(p.model).or_default();
                e.0 += a;
                e.1 += 1;
                if let Some(x) = tx {
                    let e = texels.entry(p.model).or_default();
                    e.0 += x * f64::from(a);
                    e.1 += f64::from(a);
                }
            }
        }
    }
    let tex_of = |m: usize| texels.get(&m).map(|e| e.0 / e.1.max(1e-9)).unwrap_or(0.0);
    let g = Grid::new(&vt, 8.0);
    let mut pair: BTreeMap<(usize, usize), f32> = BTreeMap::new();
    for (i, t) in vt.iter().enumerate() {
        let (a, _) = area_normal(t);
        let c = center(t);
        let mut seen = Vec::new();
        for &j in g.near(c[0], c[2]) {
            let m = owner[j as usize];
            if m == owner[i] || seen.contains(&m) {
                continue;
            }
            if let Some(h) = height_at(&vt[j as usize], c[0], c[2])
                && (h - c[1]).abs() <= TOL_Y
            {
                seen.push(m);
                *pair.entry((owner[i], m)).or_insert(0.0) += a;
            }
        }
    }
    let mut far = BTreeSet::new();
    let mut pairs = Vec::new();
    for (&(a, b), &x) in &pair {
        if a >= b {
            continue;
        }
        let y = pair.get(&(b, a)).copied().unwrap_or(0.0);
        let (aa, ab) = (area[&a], area[&b]);
        let frac = (x / aa.0).max(y / ab.0);
        if frac < PAIR_SHARE {
            continue;
        }
        let (da, db) = (aa.1 as f32 / aa.0.max(1e-3), ab.1 as f32 / ab.0.max(1e-3));
        let (ta, tb) = (tex_of(a), tex_of(b));
        let f = if (ta - tb).abs() > 1.0 {
            if ta < tb { a } else { b }
        } else if da < db {
            a
        } else {
            b
        };
        far.insert(f);
        pairs.push((if f == a { b } else { a }, f));
    }
    let mut on: BTreeMap<usize, f32> = BTreeMap::new();
    for &(n, f) in &pairs {
        *on.entry(f).or_default() += pair.get(&(f, n)).copied().unwrap_or(0.0);
    }
    let lone: BTreeSet<usize> = far
        .iter()
        .copied()
        .filter(|f| on.get(f).copied().unwrap_or(0.0).min(area[f].0) < COPY_COVER * area[f].0)
        .collect();
    far.retain(|f| !lone.contains(f));
    pairs.retain(|p| !lone.contains(&p.1));
    let near = pairs.iter().map(|p| p.0).filter(|m| !far.contains(m)).collect();
    Roles { far, near, lone }
}
