//! A course model's view: what legacy's course scene export (gt4-peek `courseout::scene_glb` in its GS state mode,
//! as gt4-ovol's course adapter 10 called it) wrote as a glTF, held in memory.
//!
//! * The drawn pieces ([`road::pieces`], frame-buffer alpha passes left out) grouped per (model, road or not), one
//!   mesh and node each: `m<model>`, `.road` for a road piece group (a tagged, opaque-textured piece of a near
//!   model), `.ground` for a group whose opaque area mostly faces up, then `#lod=400,3000` for a far copy or
//!   `#lod=0,400` for its near model. Extras `{"gt4_model":<model>,"scene_kind":"road"|"ground"|"props"}`.
//! * In a group, one primitive per (texture and look, look and depth write when untextured, depth write); vertex
//!   colors the GS bytes / 255 ([`gs_color`]), the GS scale 255 / 128 in the material's base color.
//! * Materials: textured `gt4:c<set>:t<NNN>` with `#B` (blended) or `#A` (added), `#z` (an opaque batch that
//!   writes no depth: depth write off), `#U` (a lone ground: draw layer -1); an opaque one is cut at its batches'
//!   own GS alpha test (`GsState::keep_min`, mostly GREATER 0x20: picture alpha 0x41 and up kept) when its picture
//!   has texels under it, and named `#k<keep>` when that test is not the course default
//!   (GREATER 0x20); untextured `untextured` with the same marks. Double sided, except (GT4CULL) the pieces of
//!   shapes GT4's programs draw with one face culled ([`crate::draw::cull`]): those go to single-sided materials
//!   marked `#C`, a front-culled shape's triangles with their winding turned round. A textured one wraps as its
//!   texture's GS CLAMP register says ([`crate::draw::mdls::clamp_wrap`]).
//! * Last, the walls node (`walls`: GT4's wall loops as quads), which draws nothing: only its material (a plain
//!   white `untextured`) reaches the records.

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::models::records::material::{Alpha, Blend};

use super::rnw4::{Rnw4, area_normal};
use super::road::{Piece, Roles, alpha_class};
use crate::draw::cull::Cull;
use crate::draw::gs::Picture;
use crate::draw::mdls::Set;
use crate::draw::view::{File, Prim, VMat, VMesh, VNode, View};
use crate::draw::walk::Look;

/// The near models' draw range (meters): the far copies take over beyond it.
pub const NEAR_M: f32 = 400.0;
/// The far copies' end (meters).
pub const FAR_M: f32 = 3000.0;
/// The GS color scale in the materials' base color (0x80 = 1.0).
const GS_SCALE: f32 = 255.0 / 128.0;

/// A GS vertex color as the state mode writes it: rgb the bytes / 255 (the material carries the GS scale), alpha
/// the GS alpha (0x80 = 1.0, at most 1.0); an added look's rgb weighted by its alpha.
pub fn gs_color(look: Look, c: [u8; 4]) -> [f32; 4] {
    let a = (f32::from(c[3]) / 128.0).min(1.0);
    let f = |x: u8| f32::from(x) / 255.0;
    match look {
        Look::Opaque => [f(c[0]), f(c[1]), f(c[2]), 1.0],
        Look::Blend => [f(c[0]), f(c[1]), f(c[2]), a],
        Look::Add => [f(c[0]) * a, f(c[1]) * a, f(c[2]) * a, 1.0],
    }
}

fn mark(look: Look) -> &'static str {
    match look {
        Look::Opaque => "",
        Look::Blend => "#B",
        Look::Add => "#A",
    }
}

/// A triangle's course draw order key (the course draw facts): the piece's place in the draw order (model by model,
/// batch by batch), the triangle in its batch, and the copy (a split card's blended copy after its opaque one).
fn order_key(piece: usize, tri: usize, copy: usize) -> u64 {
    ((piece as u64) << 24) | ((tri.min(0x7F_FFFF) as u64) << 1) | copy.min(1) as u64
}

/// The keep of a course batch under the course default alpha test (GREATER 0x20).
const DEFAULT_KEEP: u8 = 0x41;

/// `keep`: the lowest picture alpha the batches' alpha test keeps (0: no cut).
fn alpha_of(look: Look, keep: u8) -> Alpha {
    match look {
        Look::Opaque if keep > 0 => Alpha::Clip {
            cutoff: (f32::from(keep) - 0.5) / 255.0,
        },
        Look::Opaque => Alpha::Opaque,
        Look::Blend => Alpha::Blend {
            mode: Blend::Alpha,
            stp: false,
        },
        Look::Add => Alpha::Blend {
            mode: Blend::Add,
            stp: false,
        },
    }
}

/// A material of the view: `under` puts it a draw layer behind; an opaque one without depth writes says so.
fn vmat(name: String, texture: Option<usize>, look: Look, keep: u8, zw: bool, under: bool) -> VMat {
    let mut m = VMat::new(name, texture, None, alpha_of(look, keep));
    m.base_color = [GS_SCALE, GS_SCALE, GS_SCALE, 1.0];
    m.double_sided = true;
    m.depth_write = (look == Look::Opaque && !zw).then_some(false);
    m.draw_layer = if under { -1 } else { 0 };
    m
}

/// The course model's view. `pieces`: its tagged pieces; `roles`: its far, near and lone models; `has_walls`:
/// whether the walls node holds a segment (its material is then the view's last).
pub fn build(set: &Set, pieces: &[Piece], roles: &Roles, has_walls: bool) -> Result<View, Error> {
    let mut v = View::default();
    let mut pics: BTreeMap<(usize, usize), Option<Picture>> = BTreeMap::new();
    // (set, texture, look, keep, depth write, under, single sided)
    type MatKey = (usize, usize, Look, u8, bool, bool, bool);
    let mut mats: BTreeMap<MatKey, usize> = BTreeMap::new();
    let mut plains: BTreeMap<(Look, bool, bool, bool), usize> = BTreeMap::new();
    // (each piece with its place in the draw order: pieces come model by model, batch by batch)
    let mut groups: BTreeMap<(usize, bool), Vec<(usize, &Piece)>> = BTreeMap::new();
    for (pi, p) in pieces.iter().enumerate() {
        if p.look.is_none() {
            continue;
        }
        let is_road = p.tag.is_some() && !roles.far.contains(&p.model) && alpha_class(set, p) == 0;
        groups.entry((p.model, is_road)).or_default().push((pi, p));
    }
    let mut kids = Vec::new();
    for ((model, is_road), ps) in &groups {
        let under = roles.lone.contains(model);
        // (texture and look, look and depth write when untextured, depth write, the alpha test's keep when opaque
        // and textured, single sided)
        type Key = (Option<(usize, usize, Look)>, Option<(Look, bool)>, bool, u8, bool);
        let mut prims: BTreeMap<Key, Prim> = BTreeMap::new();
        for &(pi, p) in ps {
            // GT4CULL: a piece of a shape the programs draw with one face culled goes single sided, its winding
            // turned round when the front is the culled face
            let single = p.cull.is_some_and(Cull::single);
            let turn = p.cull == Some(Cull::Front);
            let st = match (p.set, p.texture) {
                (Some(s), Some(t)) if set.tex.get(s).is_some_and(|x| t < x.entries.len()) => Some((s, t)),
                _ => None,
            };
            // (look, keep) per primitive the piece goes into: a card blended under GREATER 0x7F with depth writes
            // (`Batch::full_split`) is opaque where its texels pass, plus a blended copy for the partly clear
            // texels that fail into color
            let looks: Vec<(Look, u8)> = match p.batch.full_split() {
                Some(sp) => {
                    let partly = sp.fail_blends
                        && st.is_some_and(|(s, t)| {
                            pics.entry((s, t))
                                .or_insert_with(|| set.picture(s, t))
                                .as_ref()
                                .is_some_and(|pic| pic.rgba.chunks_exact(4).any(|x| x[3] > 0 && x[3] < sp.keep))
                        });
                    let mut v = vec![(Look::Opaque, sp.keep)];
                    if partly {
                        v.push((Look::Blend, 0));
                    }
                    v
                }
                None => vec![(p.look.unwrap_or(Look::Opaque), p.batch.gs.keep_min())],
            };
            for (copy, (look, keep)) in looks.into_iter().enumerate() {
                let tex = st.map(|(s, t)| (s, t, look));
                let zw = p.zwrite || look != Look::Opaque;
                let keep = if tex.is_some() && look == Look::Opaque { keep } else { 0 };
                let pr = prims
                    .entry((tex, tex.is_none().then_some((look, zw)), zw, keep, single))
                    .or_default();
                let base = pr.pos.len() as u32;
                for x in &p.batch.verts {
                    pr.pos.push(x.p);
                    pr.uv.push(x.uv);
                    pr.col.push(match x.c {
                        Some(c) => gs_color(look, c),
                        None => [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0],
                    });
                }
                for (ti, t) in p.batch.tris.iter().enumerate() {
                    let t = if turn { [t[0], t[2], t[1]] } else { *t };
                    pr.idx.extend(t.iter().map(|&i| base + i));
                    pr.order.push(order_key(pi, ti, copy));
                }
            }
        }
        let mut list = Vec::new();
        for ((key, plain, zw, keep, single), mut pr) in prims {
            let mi = match key {
                Some((s, t, look)) => {
                    if let Some(&m) = mats.get(&(s, t, look, keep, zw, under, single)) {
                        m
                    } else {
                        let pic = pics.entry((s, t)).or_insert_with(|| set.picture(s, t)).clone();
                        let pic = pic.ok_or_else(|| Error(format!("course model: texture {s}/{t} does not read")))?;
                        // cut only where the test drops texels of this picture
                        let cut = if keep > 0 && pic.rgba.chunks_exact(4).any(|x| x[3] < keep) {
                            keep
                        } else {
                            0
                        };
                        v.files.push(File {
                            name: format!("c{s}_t{:03}", t + 1),
                            pic,
                        });
                        v.images.push(v.files.len() - 1);
                        let zm = if look == Look::Opaque && !zw { "#z" } else { "" };
                        let mut name = format!("gt4:c{s}:t{:03}{}{zm}", t + 1, mark(look));
                        if under {
                            name.push_str("#U");
                        }
                        if keep != DEFAULT_KEEP && look == Look::Opaque {
                            name.push_str(&format!("#k{keep:02X}"));
                        }
                        if single {
                            name.push_str("#C");
                        }
                        let mut m = vmat(name, Some(v.images.len() - 1), look, cut, zw, under);
                        m.wrap = set.wrap(s, t);
                        m.double_sided = !single;
                        v.materials.push(m);
                        mats.insert((s, t, look, keep, zw, under, single), v.materials.len() - 1);
                        v.materials.len() - 1
                    }
                }
                None => {
                    let (look, zw) = plain.unwrap_or((Look::Opaque, true));
                    *plains.entry((look, zw, under, single)).or_insert_with(|| {
                        let zm = if look == Look::Opaque && !zw { "#z" } else { "" };
                        let name = format!(
                            "untextured{}{zm}{}{}",
                            mark(look),
                            if under { "#U" } else { "" },
                            if single { "#C" } else { "" }
                        );
                        let mut m = vmat(name, None, look, 0, zw, under);
                        m.double_sided = !single;
                        v.materials.push(m);
                        v.materials.len() - 1
                    })
                }
            };
            pr.material = mi;
            list.push(pr);
        }
        let lod = if roles.far.contains(model) {
            format!("#lod={NEAR_M},{FAR_M}")
        } else if roles.near.contains(model) {
            format!("#lod=0,{NEAR_M}")
        } else {
            String::new()
        };
        // a group that is not road but lies flat (most of its opaque area facing up) is ground
        let ground = !*is_road && {
            let (mut up, mut all) = (0f32, 0f32);
            for (_, p) in ps.iter().filter(|p| p.1.look == Some(Look::Opaque)) {
                for t in &p.tris {
                    let (a, n) = area_normal(t);
                    all += a;
                    if n[1].abs() > 0.8 {
                        up += a;
                    }
                }
            }
            all > 0.0 && up >= 0.7 * all
        };
        let name = format!(
            "m{model}{}{lod}",
            if *is_road {
                ".road"
            } else if ground {
                ".ground"
            } else {
                ""
            }
        );
        let kind = if *is_road {
            "road"
        } else if ground {
            "ground"
        } else {
            "props"
        };
        v.meshes.push(VMesh {
            name: name.clone(),
            prims: list.into_iter().filter(|p| !p.idx.is_empty()).collect(),
        });
        v.nodes.push(VNode {
            name,
            mesh: Some(v.meshes.len() - 1),
            extras: format!("{{\"gt4_model\":{model},\"scene_kind\":\"{kind}\"}}"),
            ..VNode::default()
        });
        kids.push(v.nodes.len() - 1);
    }
    // the walls (physics, not drawn): one plain white material
    let mut wp = Prim::default();
    if has_walls {
        let mut m = VMat::new("untextured".into(), None, None, Alpha::Opaque);
        m.double_sided = true;
        v.materials.push(m);
        wp.material = v.materials.len() - 1;
        wp.pos = vec![[0.0; 3]; 3];
        wp.uv = vec![[0.0; 2]; 3];
        wp.idx = vec![0, 1, 2];
    }
    v.meshes.push(VMesh {
        name: "walls".into(),
        prims: if has_walls { vec![wp] } else { Vec::new() },
    });
    v.nodes.push(VNode {
        name: "walls".into(),
        mesh: Some(v.meshes.len() - 1),
        extras: "{\"ow_wall\":true,\"scene_kind\":\"wall\"}".into(),
        ..VNode::default()
    });
    kids.push(v.nodes.len() - 1);
    v.nodes.push(VNode {
        name: "gt4 course".into(),
        children: kids,
        ..VNode::default()
    });
    v.root = v.nodes.len() - 1;
    Ok(v)
}

/// Whether legacy's walls node holds a segment: GT4's wall loops when the course has any (each closed loop has at
/// least one), else RNW4's open edges (any edge used by one triangle).
pub fn has_walls(r: &Rnw4) -> bool {
    if !r.wall_loops().is_empty() {
        return true;
    }
    let mut count: BTreeMap<(u16, u16), u32> = BTreeMap::new();
    for t in &r.tris {
        for k in 0..3 {
            let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    count.values().any(|&n| n == 1)
}
