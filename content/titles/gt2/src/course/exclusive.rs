//! What a renderer that draws past GT2's visibility lists must still leave out, per camera section: the sections
//! GT2 never draws together with the ones it does (a road under a road), and the trackside instances of other
//! groups that stand where something drawn instead stands.
//!
//! Sections: with the camera in section `s`, the drawn set `D` is `s` and its level 0-2 entries; a section not in
//! `D` is left out when its top-view footprint (cells of [`CELL`] m under its high mesh's faces) shares at least
//! [`MIN_CELLS`] cells with a section in `D` and no camera section's drawn set holds both. Groups: the OR of the
//! instance-group masks of every section in the visibility list (level 3 included). Objects: an instance of a group
//! the camera's section does not list is left out when it overlaps (within [`OBJECT_GAP`] m in height, at least
//! [`OBJECT_MIN_CELLS`] cells) a section or instance drawn instead.

use std::collections::{HashMap, HashSet, VecDeque};

use super::tro::{Instance, Mesh, Section, Tro};
use super::view::instance_matrix;

/// Footprint cell size, meters.
pub const CELL: f64 = 1.0;
/// Shared cells that make two sections overlap.
pub const MIN_CELLS: u32 = 4;
/// Height within which an instance and what it overlaps conflict (meters).
pub const OBJECT_GAP: f32 = 8.0;
/// Shared cells that make an instance conflict.
pub const OBJECT_MIN_CELLS: u32 = 16;

const OFF: [f64; 2] = [0.4371, 0.6173];

fn footprint(center: [i32; 3], hi: &Mesh) -> Vec<(i32, i32)> {
    let o = |c: i32| f64::from(c & !0x3F_FFFF) / 65536.0;
    let (ox, oz) = (o(center[0]), o(center[2]));
    let xz = |k: u16| -> [f64; 2] {
        let v = hi.vertices.get(usize::from(k)).copied().unwrap_or([0; 3]);
        [ox + f64::from(v[0]) / 64.0, oz + f64::from(v[1]) / 64.0]
    };
    let mut cells = Vec::new();
    for li in 0..8 {
        for f in hi.list(li) {
            let n = f.v.len();
            let tris: &[[usize; 3]] = if n == 4 { &[[0, 1, 2], [0, 2, 3]] } else { &[[0, 1, 2]] };
            for t in tris {
                let p = t.map(|k| xz(f.v[k]));
                let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
                if area.abs() < 1e-6 {
                    continue;
                }
                let (x0, x1) = (
                    p.iter().map(|q| q[0]).fold(f64::MAX, f64::min),
                    p.iter().map(|q| q[0]).fold(f64::MIN, f64::max),
                );
                let (z0, z1) = (
                    p.iter().map(|q| q[1]).fold(f64::MAX, f64::min),
                    p.iter().map(|q| q[1]).fold(f64::MIN, f64::max),
                );
                for cx in ((x0 / CELL - OFF[0]).floor() as i32)..=((x1 / CELL).ceil() as i32) {
                    for cz in ((z0 / CELL - OFF[1]).floor() as i32)..=((z1 / CELL).ceil() as i32) {
                        let q = [(f64::from(cx) + OFF[0]) * CELL, (f64::from(cz) + OFF[1]) * CELL];
                        let side =
                            |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (q[0] - a[0]) * (b[1] - a[1]);
                        let (d0, d1, d2) = (side(p[0], p[1]), side(p[1], p[2]), side(p[2], p[0]));
                        if (d0 > 0.0 && d1 > 0.0 && d2 > 0.0) || (d0 < 0.0 && d1 < 0.0 && d2 < 0.0) {
                            cells.push((cx, cz));
                        }
                    }
                }
            }
        }
    }
    cells.sort_unstable();
    cells.dedup();
    cells
}

/// Per camera section: the sections to leave out (sorted).
pub fn hide_lists(t: &Tro) -> Vec<Vec<u16>> {
    let foot: Vec<Vec<(i32, i32)>> = t.sections.iter().map(|s| footprint(s.center, &s.hi)).collect();
    let vis: Vec<&[[u16; 2]]> = t.sections.iter().map(|s| s.vis.as_slice()).collect();
    hide_from(&foot, &vis)
}

/// Per camera section: the trackside instance groups GT2 draws (bit g = group g).
pub fn group_masks(t: &Tro) -> Vec<u32> {
    t.sections
        .iter()
        .map(|s| {
            s.vis
                .iter()
                .filter_map(|e| t.sections.get(usize::from(e[0])))
                .fold(0, |m, l| m | l.mask)
        })
        .collect()
}

type Shared = HashMap<(u16, u16), u32>;

fn pairs<'a>(foot: &[Vec<(i32, i32)>], vis: &'a [&'a [[u16; 2]]]) -> (Shared, impl Fn(usize, usize) -> bool + 'a) {
    let n = foot.len();
    let mut claims: Vec<((i32, i32), u16)> = foot
        .iter()
        .enumerate()
        .flat_map(|(i, cells)| cells.iter().map(move |&c| (c, i as u16)))
        .collect();
    claims.sort_unstable();
    let mut shared: Shared = HashMap::new();
    for run in claims.chunk_by(|a, b| a.0 == b.0) {
        for (k, a) in run.iter().enumerate() {
            for b in &run[k + 1..] {
                *shared.entry((a.1.min(b.1), a.1.max(b.1))).or_default() += 1;
            }
        }
    }
    let drawn = |s: usize| {
        std::iter::once(s)
            .chain(vis[s].iter().filter(|e| e[1] < 3).map(|e| usize::from(e[0])))
            .filter(|&i| i < n)
    };
    let mut seen_from: Vec<Vec<u32>> = vec![Vec::new(); n];
    for s in 0..n {
        for i in drawn(s) {
            seen_from[i].push(s as u32);
        }
    }
    for v in &mut seen_from {
        v.sort_unstable();
        v.dedup();
    }
    let together = move |a: usize, b: usize| {
        let (x, y) = (&seen_from[a], &seen_from[b]);
        let (mut i, mut j) = (0, 0);
        while i < x.len() && j < y.len() {
            match x[i].cmp(&y[j]) {
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => return true,
            }
        }
        false
    };
    (shared, together)
}

fn hide_from(foot: &[Vec<(i32, i32)>], vis: &[&[[u16; 2]]]) -> Vec<Vec<u16>> {
    let n = foot.len();
    let (shared, together) = pairs(foot, vis);
    let drawn = |s: usize| {
        std::iter::once(s)
            .chain(vis[s].iter().filter(|e| e[1] < 3).map(|e| usize::from(e[0])))
            .filter(|&i| i < n)
    };
    let mut overlaps: Vec<Vec<u16>> = vec![Vec::new(); n];
    for (&(a, b), &c) in &shared {
        if c >= MIN_CELLS && !together(usize::from(a), usize::from(b)) {
            overlaps[usize::from(a)].push(b);
            overlaps[usize::from(b)].push(a);
        }
    }
    let mut in_d = vec![false; n];
    (0..n)
        .map(|s| {
            let d: Vec<usize> = drawn(s).collect();
            for &i in &d {
                in_d[i] = true;
            }
            let mut hide: Vec<u16> = d
                .iter()
                .flat_map(|&i| overlaps[i].iter().copied())
                .filter(|&u| !in_d[usize::from(u)])
                .collect();
            hide.sort_unstable();
            hide.dedup();
            for &i in &d {
                in_d[i] = false;
            }
            hide
        })
        .collect()
}

type Sample = ((i32, i32), f32);

fn tri_samples(p: [[f64; 3]; 3], out: &mut Vec<Sample>) {
    let q2 = |k: usize| [p[k][0], p[k][2]];
    let (a, b, c) = (q2(0), q2(1), q2(2));
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    if area.abs() < 1e-6 {
        return;
    }
    let x0 = a[0].min(b[0]).min(c[0]);
    let x1 = a[0].max(b[0]).max(c[0]);
    let z0 = a[1].min(b[1]).min(c[1]);
    let z1 = a[1].max(b[1]).max(c[1]);
    for cx in ((x0 / CELL - OFF[0]).floor() as i32)..=((x1 / CELL).ceil() as i32) {
        for cz in ((z0 / CELL - OFF[1]).floor() as i32)..=((z1 / CELL).ceil() as i32) {
            let q = [(f64::from(cx) + OFF[0]) * CELL, (f64::from(cz) + OFF[1]) * CELL];
            let side = |u: [f64; 2], v: [f64; 2]| (v[0] - u[0]) * (q[1] - u[1]) - (q[0] - u[0]) * (v[1] - u[1]);
            let (d0, d1, d2) = (side(b, c), side(c, a), side(a, b));
            if (d0 > 0.0 && d1 > 0.0 && d2 > 0.0) || (d0 < 0.0 && d1 < 0.0 && d2 < 0.0) {
                let h = (d0 * p[0][1] + d1 * p[1][1] + d2 * p[2][1]) / area;
                out.push(((cx, cz), h as f32));
            }
        }
    }
}

fn mesh_samples(m: &Mesh, world: impl Fn(&[i16; 3]) -> [f64; 3], out: &mut Vec<Sample>) {
    for li in 0..8 {
        for f in m.list(li) {
            let n = f.v.len();
            let tris: &[[usize; 3]] = if n == 4 {
                &[[0, 1, 2], [0, 2, 3]]
            } else if n == 3 {
                &[[0, 1, 2]]
            } else {
                &[]
            };
            for t in tris {
                let p = t.map(|k| world(m.vertices.get(usize::from(f.v[k])).unwrap_or(&[0; 3])));
                tri_samples(p, out);
            }
        }
    }
}

fn section_samples(s: &Section) -> Vec<Sample> {
    let o = |c: i32| f64::from(c & !0x3F_FFFF) / 65536.0;
    let org = [o(s.center[0]), o(s.center[1]), o(s.center[2])];
    let mut v = Vec::new();
    mesh_samples(
        &s.hi,
        |p| {
            [
                org[0] + f64::from(p[0]) / 64.0,
                org[1] + f64::from(p[2]) / 64.0,
                org[2] + f64::from(p[1]) / 64.0,
            ]
        },
        &mut v,
    );
    v
}

fn instance_samples(t: &Tro, inst: &Instance) -> Vec<Sample> {
    let m4 = instance_matrix(inst);
    let mut v = Vec::new();
    let mut seen = Vec::new();
    let list = usize::try_from(inst.object).ok().and_then(|o| t.head.objects.get(o));
    for &[_, model] in list.map_or(&[][..], |l| l.as_slice()) {
        if seen.contains(&model) {
            continue;
        }
        seen.push(model);
        let Some(m) = t.models.get(model as usize) else {
            continue;
        };
        let sc = 2f64.powi(i32::from(m.shift.unwrap_or(22)) - 12) / 65536.0;
        mesh_samples(
            m,
            |p| {
                let l = [f64::from(p[0]) * sc, f64::from(p[1]) * sc, f64::from(p[2]) * sc];
                std::array::from_fn(|r| m4[12 + r] + (0..3).map(|c| m4[c * 4 + r] * l[c]).sum::<f64>())
            },
            &mut v,
        );
    }
    v
}

/// Owners: a section (below the section count) or an instance (the count plus its place in `ids`).
struct Conflicts {
    ids: Vec<[u16; 2]>,
    with: Vec<Vec<(usize, u32)>>,
}

fn conflicts(t: &Tro, gap: f32, min_cells: u32) -> Conflicts {
    let n = t.sections.len();
    let masks = group_masks(t);
    let mut gg = [0u32; 32];
    let mut sg = vec![0u32; n];
    for (c, s) in t.sections.iter().enumerate() {
        let m = masks[c];
        for (g, x) in gg.iter_mut().enumerate() {
            if m & (1 << g) != 0 {
                *x |= m;
            }
        }
        for k in std::iter::once(c)
            .chain(s.vis.iter().filter(|e| e[1] < 3).map(|e| usize::from(e[0])))
            .filter(|&k| k < n)
        {
            sg[k] |= m;
        }
    }
    let bit = |g: u16| if g < 32 { 1u32 << g } else { u32::MAX };
    let mut ids: Vec<[u16; 2]> = Vec::new();
    for (g, insts) in t.head.instance_groups.iter().enumerate() {
        ids.extend((0..insts.len()).map(|i| [g as u16, i as u16]));
    }
    let apart = |j: usize, o: usize| {
        let g = ids[j][0];
        if o < n {
            sg[o] & bit(g) == 0
        } else {
            o != n + j && gg[usize::from(g)] & bit(ids[o - n][0]) == 0
        }
    };
    let mut all: Vec<((i32, i32), u32, f32)> = Vec::new();
    let mut own = n;
    for insts in &t.head.instance_groups {
        for inst in insts {
            all.extend(instance_samples(t, inst).into_iter().map(|(c, h)| (c, own as u32, h)));
            own += 1;
        }
    }
    if all.is_empty() {
        return Conflicts {
            with: vec![Vec::new(); ids.len()],
            ids,
        };
    }
    let covered: HashSet<(i32, i32)> = all.iter().map(|x| x.0).collect();
    for (k, s) in t.sections.iter().enumerate() {
        all.extend(
            section_samples(s)
                .into_iter()
                .filter(|(c, _)| covered.contains(c))
                .map(|(c, h)| (c, k as u32, h)),
        );
    }
    all.sort_unstable_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let mut hits: Vec<(u32, u32, (i32, i32))> = Vec::new();
    for run in all.chunk_by(|a, b| a.0 == b.0) {
        for x in run.iter().filter(|x| x.1 as usize >= n) {
            let j = x.1 as usize - n;
            if ids[j][0] >= 32 {
                continue;
            }
            for y in run {
                if y.1 != x.1 && (y.2 - x.2).abs() <= gap && apart(j, y.1 as usize) {
                    hits.push((x.1, y.1, x.0));
                }
            }
        }
    }
    drop(all);
    hits.sort_unstable();
    hits.dedup();
    let mut with: Vec<Vec<(usize, u32)>> = vec![Vec::new(); ids.len()];
    for run in hits.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
        if run.len() as u32 >= min_cells {
            with[run[0].0 as usize - n].push((run[0].1 as usize, run.len() as u32));
        }
    }
    Conflicts { ids, with }
}

/// Per camera section: the trackside instances [group, index] to leave out (sorted), given the section hides.
pub fn object_hides(t: &Tro, hide: &[Vec<u16>]) -> Vec<Vec<[u16; 2]>> {
    let cf = conflicts(t, OBJECT_GAP, OBJECT_MIN_CELLS);
    greedy(t.sections.len(), &group_masks(t), &group_hops(t), &cf, hide)
}

fn group_hops(t: &Tro) -> Vec<Vec<u32>> {
    let n = t.sections.len();
    let masks = group_masks(t);
    (0..32)
        .map(|g| {
            let mut d = vec![u32::MAX; n];
            let mut q = VecDeque::new();
            for (s, m) in masks.iter().enumerate() {
                if m & (1 << g) != 0 {
                    d[s] = 0;
                    q.push_back(s);
                }
            }
            while let Some(s) = q.pop_front() {
                let sec = &t.sections[s];
                for k in [usize::from(sec.prev), usize::from(sec.next)] {
                    if k < n && d[k] == u32::MAX {
                        d[k] = d[s] + 1;
                        q.push_back(k);
                    }
                }
            }
            d
        })
        .collect()
}

fn greedy(n: usize, masks: &[u32], hops: &[Vec<u32>], cf: &Conflicts, hide: &[Vec<u16>]) -> Vec<Vec<[u16; 2]>> {
    let conflicted: Vec<usize> = (0..cf.ids.len()).filter(|&j| !cf.with[j].is_empty()).collect();
    let mut sec_drawn = vec![true; n];
    let mut inst_drawn = vec![false; cf.ids.len()];
    (0..n)
        .map(|s| {
            let m = masks[s];
            let listed = |g: u16| g >= 32 || m & (1 << g) != 0;
            let hidden: &[u16] = hide.get(s).map_or(&[], |h| h.as_slice());
            for &k in hidden {
                if usize::from(k) < n {
                    sec_drawn[usize::from(k)] = false;
                }
            }
            for (j, id) in cf.ids.iter().enumerate() {
                inst_drawn[j] = listed(id[0]);
            }
            let mut order: Vec<usize> = conflicted.iter().copied().filter(|&j| !listed(cf.ids[j][0])).collect();
            order.sort_by_key(|&j| {
                (
                    hops.get(usize::from(cf.ids[j][0])).map_or(u32::MAX, |h| h[s]),
                    cf.ids[j],
                )
            });
            for (j, id) in cf.ids.iter().enumerate() {
                if !listed(id[0]) && cf.with[j].is_empty() {
                    inst_drawn[j] = true;
                }
            }
            let mut out = Vec::new();
            for j in order {
                if cf.with[j]
                    .iter()
                    .any(|&(o, _)| if o < n { sec_drawn[o] } else { inst_drawn[o - n] })
                {
                    out.push(cf.ids[j]);
                } else {
                    inst_drawn[j] = true;
                }
            }
            for &k in hidden {
                if usize::from(k) < n {
                    sec_drawn[usize::from(k)] = true;
                }
            }
            out.sort_unstable();
            out
        })
        .collect()
}
