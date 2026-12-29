//! A course's look and view: what the picture adds around the course's meshes, read once at
//! load, and which of its items a frame draws.
//!
//! * [`CourseLook`]: the horizon fills, the sky glow toward the sky's light, the lens flare's spot (day only) and
//!   the bloom of a day or night course. The light is where the painted sky is brightest (GT2 has no light
//!   direction), read from the camera-centered items' texels.
//! * [`CourseView`]: the frame's draw rules for a course's items, from the records' own facts: the track sections
//!   GT2 never draws from the camera's section (`DrawSections::hide`), the trackside instances that overlap what it
//!   draws instead (`DrawSections::objects`), each instance's level of detail by GT2's rule with the reach three
//!   times GT2's, crossed with a screen-door fade over a band round each limit, and a section's curved mesh near
//!   the camera, its original (`section NNN flat`) farther out.
//!
//! Title-neutral: a course without these facts (no sky items, no sections, no LOD extras) draws without them.

use std::collections::HashMap;

use engine_render::{Bloom, Camera, Flare, Horizon, Lamp, Lamps, MAX_LAMPS, Mat4, PictureLook, SkyGlow, mat4_mul, mat4_transform_point};
use ovol::models::records::course::{Course, Physics, Reflection};
use ovol::models::records::material::VertexColor;
use ovol::models::records::mesh::{Colors, Indices, Mesh};
use ovol::models::records::model::{Instance, Placement};
use ovol::models::records::texture::TexSet;

use crate::convert::conv::positions;
use crate::convert::decode::decode_quiet;
use crate::drawable::Report;
use crate::roadcells::{Edge, Inside, RoadCells};

/// What a course's picture adds around its meshes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseLook {
    /// GT1 / GT2's fills above and below the horizon.
    pub horizon: Option<Horizon>,
    pub sky: Option<SkyGlow>,
    pub flare: Option<Flare>,
    /// A night course: night bloom, no flare, its lamps.
    pub night: bool,
    /// A night course's lamps (its own glows over the ground; [`LAMP_GROUND`], [`LAMP_CAR`]).
    pub lamps: Vec<Lamp>,
    /// Toward the painted sky's brightest spot (unit, world; None: no sky items to read): the sun of a course that
    /// stores none ([`crate::SkyLight`]).
    pub sun: Option<[f32; 3]>,
    /// The painted sky as a cube of directions (the sky probe's source; None: no sky items), read once here.
    pub dome: Option<std::sync::Arc<crate::skyprobe::SkyDome>>,
}

/// How much the night lamps light the course's own faces and the cars (`LAMP_CAR`).
pub const LAMP_GROUND: f32 = 0.42;
pub const LAMP_CAR: f32 = 0.6;
/// Lamps farther than this from the eye are not lit.
const LAMP_REACH_M: f32 = 220.0;

/// The lines of a course's picture at scale 1 (the titles' 240-line race screen; the tube's standard field).
pub const PICTURE_LINES: u32 = engine_render::STANDARD_LINES;

impl CourseLook {
    /// The picture's look at internal scale `scale` seen from `eye`, the CRT last: the nearest [`MAX_LAMPS`] lamps
    /// within reach, each fading out over the last quarter before the first one left out.
    pub fn picture(&self, scale: u32, eye: [f32; 3]) -> PictureLook {
        PictureLook {
            scale,
            lines: PICTURE_LINES,
            crt: true,
            horizon: self.horizon,
            sky: self.sky,
            bloom: Some(if self.night { Bloom::NIGHT } else { Bloom::DAY }),
            flare: self.flare,
            dither: true,
            lamps: self.near_lamps(eye),
        }
    }

    fn near_lamps(&self, eye: [f32; 3]) -> Lamps {
        let mut out = Lamps::default();
        if self.lamps.is_empty() {
            return out;
        }
        let mut near: Vec<(f32, &Lamp)> = self
            .lamps
            .iter()
            .map(|l| {
                let d: [f32; 3] = std::array::from_fn(|k| l.at[k] - eye[k]);
                (dot(d, d).sqrt(), l)
            })
            .filter(|(d, _)| *d < LAMP_REACH_M)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let cut = near.get(MAX_LAMPS).map_or(LAMP_REACH_M, |x| x.0);
        for (d, l) in near.into_iter().take(MAX_LAMPS) {
            let fade = ((cut - d) / (0.25 * cut)).clamp(0.0, 1.0);
            out.lamps[out.count as usize] = Lamp { fade, ..*l };
            out.count += 1;
        }
        out
    }

    /// The look of `course`: its sky's light from the camera-centered instances of its resident groups.
    pub fn of(course: &Course, texset: Option<&TexSet>, report: &mut Report) -> CourseLook {
        let scene = course.scene.as_ref();
        let night = scene.is_some_and(|s| s.reflection == Reflection::Night);
        let horizon = scene.map(|s| Horizon {
            above: s.sky.above.map(|c| f32::from(c) / 255.0),
            below: s.sky.below.map(|c| f32::from(c) / 255.0),
        });
        let samples = SkySamples::of(course, texset);
        let t0 = std::time::Instant::now();
        let dome = (!samples.tris.is_empty()).then(|| {
            let (texels, cover) = samples.grid(crate::skyprobe::PROBE_SIZE);
            std::sync::Arc::new(crate::skyprobe::SkyDome::new(
                crate::skyprobe::PROBE_SIZE,
                texels,
                cover,
                horizon,
                course.exposure.filter(|e| e.is_finite() && *e > 0.0).unwrap_or(1.0),
                t0.elapsed().as_secs_f32() * 1000.0,
            ))
        });
        let light = samples.light();
        let sky = light.map(|l| glow(&l, night));
        let flare = match (&light, night) {
            (Some(l), false) => samples.spot(l.dir).and_then(|spot| flare(l, spot)),
            _ => None,
        };
        match &light {
            Some(l) => report.note(format!(
                "course look: {} sky light at azimuth {:.0}, elevation {:.0} degrees (luma {:.2} there, {:.2} overall){}",
                if night { "night" } else { "day" },
                l.dir[0].atan2(l.dir[2]).to_degrees().rem_euclid(360.0),
                l.dir[1].asin().to_degrees(),
                l.peak,
                l.mean,
                if flare.is_some() { ", lens flare" } else { "" }
            )),
            None => report.note("course look: no sky items to read a light from (no sky glow, no flare)"),
        }
        CourseLook {
            horizon,
            sky,
            flare,
            night,
            lamps: Vec::new(),
            sun: light.map(|l| l.dir),
            dome,
        }
    }
}

/// Where the painted sky is brightest.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SkyLight {
    /// Toward the light (unit).
    dir: [f32; 3],
    /// The neighborhood's luma and the whole sky's.
    peak: f32,
    mean: f32,
    /// The neighborhood's mean color.
    color: [f32; 3],
}

/// One sky triangle: its directions (unit), its texture's image, its UVs and vertex colors.
struct SkyTri {
    dirs: [[f32; 3]; 3],
    /// The texture (an index into [`SkySamples::images`]) and the corners' UVs.
    tex: Option<(usize, [[f32; 2]; 3])>,
    colors: [[f32; 3]; 3],
}

struct SkySamples {
    tris: Vec<SkyTri>,
    images: Vec<engine_render::Image>,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(p: [f32; 3]) -> Option<[f32; 3]> {
    let r = dot(p, p).sqrt();
    (r > 1e-6).then(|| p.map(|x| x / r))
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

impl SkySamples {
    fn of(course: &Course, texset: Option<&TexSet>) -> SkySamples {
        let mut out = SkySamples {
            tris: Vec::new(),
            images: Vec::new(),
        };
        let mut cache: HashMap<(u32, u16), Option<usize>> = HashMap::new();
        for group in &course.resident {
            for inst in group
                .instances
                .iter()
                .filter(|i| i.placement == Placement::CameraCentred)
            {
                let mesh = if inst.mesh & ovol::models::records::model::SHARED != 0 {
                    course
                        .shared
                        .get((inst.mesh & !ovol::models::records::model::SHARED) as usize)
                } else {
                    group.meshes.get(inst.mesh as usize)
                };
                if let Some(mesh) = mesh {
                    out.add(course, texset, inst, mesh, &mut cache);
                }
            }
        }
        out
    }

    fn add(
        &mut self,
        course: &Course,
        texset: Option<&TexSet>,
        inst: &Instance,
        mesh: &Mesh,
        cache: &mut HashMap<(u32, u16), Option<usize>>,
    ) {
        let l = &inst.linear;
        let world =
            |p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| l[0][r] * p[0] + l[1][r] * p[1] + l[2][r] * p[2]) };
        let pos = positions(&mesh.positions);
        let idx: Vec<u32> = match &mesh.indices {
            Indices::U16(v) => v.iter().map(|&i| u32::from(i)).collect(),
            Indices::U32(v) => v.clone(),
        };
        let color = |k: usize| -> [f32; 3] {
            match &mesh.colors {
                Some(Colors::U8(c)) => c
                    .get(k)
                    .map_or([1.0; 3], |c| std::array::from_fn(|i| f32::from(c[i]) / 255.0)),
                Some(Colors::F32(c)) => c.get(k).map_or([1.0; 3], |c| [c[0], c[1], c[2]]),
                None => [1.0; 3],
            }
        };
        for range in &mesh.ranges {
            let Some(mat) = course.materials.get(range.material as usize) else {
                continue;
            };
            let k2 = if mat.vertex_color == VertexColor::Ps1 { 2.0 } else { 1.0 };
            let image = match (&mat.texture, texset) {
                (Some(t), Some(set)) => *cache.entry((t.texture, t.palette)).or_insert_with(|| {
                    let img = set
                        .textures
                        .get(t.texture as usize)
                        .and_then(|tx| decode_quiet(tx, t.palette))?;
                    self.images.push(img);
                    Some(self.images.len() - 1)
                }),
                _ => None,
            };
            let end = (range.first + range.count) as usize;
            let Some(ix) = idx.get(range.first as usize..end.min(idx.len())) else {
                continue;
            };
            for t in ix.chunks_exact(3) {
                let v = [t[0] as usize, t[1] as usize, t[2] as usize];
                if v.iter().any(|&k| k >= pos.len()) {
                    continue;
                }
                let Some(dirs) = v.map(|k| unit(world(pos[k]))).into_iter().collect::<Option<Vec<_>>>() else {
                    continue;
                };
                let tex = match (image, &mesh.uvs) {
                    (Some(im), Some(uv)) if v.iter().all(|&k| k < uv.len()) => Some((im, v.map(|k| uv[k]))),
                    _ => None,
                };
                self.tris.push(SkyTri {
                    dirs: [dirs[0], dirs[1], dirs[2]],
                    tex,
                    colors: v.map(|k| color(k).map(|c| c * k2)),
                });
            }
        }
    }

    /// The color at barycentric `w` of triangle `t` (texel times vertex color), None where the texel is clear.
    fn color(&self, t: &SkyTri, w: [f32; 3]) -> Option<[f32; 3]> {
        let vc: [f32; 3] =
            std::array::from_fn(|c| t.colors[0][c] * w[0] + t.colors[1][c] * w[1] + t.colors[2][c] * w[2]);
        let mut tc = [1.0f32; 3];
        if let Some((im, uv)) = &t.tex {
            let img = &self.images[*im];
            let u: [f32; 2] = std::array::from_fn(|c| uv[0][c] * w[0] + uv[1][c] * w[1] + uv[2][c] * w[2]);
            let x = ((u[0] * img.width as f32) as i64).clamp(0, i64::from(img.width) - 1) as usize;
            let y = ((u[1] * img.height as f32) as i64).clamp(0, i64::from(img.height) - 1) as usize;
            let o = (y * img.width as usize + x) * 4;
            if img.rgba[o + 3] < 64 {
                return None;
            }
            tc = std::array::from_fn(|c| f32::from(img.rgba[o + c]) / 255.0);
        }
        Some(std::array::from_fn(|c| (tc[c] * vc[c]).min(1.0)))
    }

    /// The sky over a cube of `size` x `size` faces (engine_render::probe's layout): per texel the mean color of
    /// its 2 x 2 samples that hit a sky triangle (the last triangle listed over the earlier ones, a clear texel
    /// letting the earlier show), and the share of samples that hit. Triangles are binned by 8 x 8 cells a face.
    fn grid(&self, size: u32) -> (Vec<[f32; 3]>, Vec<f32>) {
        use engine_render::probe::{dir_of, face_of};
        const CELLS: u32 = 8;
        let cell_of = |d: [f32; 3]| -> usize {
            let (f, u, v) = face_of(d);
            let cu = ((u * CELLS as f32) as u32).min(CELLS - 1);
            let cv = ((v * CELLS as f32) as u32).min(CELLS - 1);
            f * (CELLS * CELLS) as usize + (cv * CELLS + cu) as usize
        };
        // each cell's center and its angular radius (cos of it)
        let mut cells: Vec<([f32; 3], f32)> = Vec::with_capacity(6 * (CELLS * CELLS) as usize);
        for f in 0..6 {
            for cv in 0..CELLS {
                for cu in 0..CELLS {
                    let k = |a: u32| a as f32 / CELLS as f32;
                    let c = unit(dir_of(f, k(cu) + 0.5 / CELLS as f32, k(cv) + 0.5 / CELLS as f32))
                        .unwrap_or([0.0, 1.0, 0.0]);
                    let mut lo = 1.0f32;
                    for (a, b) in [(cu, cv), (cu + 1, cv), (cu, cv + 1), (cu + 1, cv + 1)] {
                        if let Some(d) = unit(dir_of(f, k(a), k(b))) {
                            lo = lo.min(dot(c, d));
                        }
                    }
                    cells.push((c, lo.clamp(-1.0, 1.0).acos()));
                }
            }
        }
        let mut bins: Vec<Vec<u32>> = vec![Vec::new(); cells.len()];
        for (ti, t) in self.tris.iter().enumerate() {
            let Some(c) = unit(std::array::from_fn(|r| t.dirs[0][r] + t.dirs[1][r] + t.dirs[2][r])) else {
                continue;
            };
            let th = t
                .dirs
                .iter()
                .map(|d| dot(c, *d).clamp(-1.0, 1.0).acos())
                .fold(0.0f32, f32::max);
            for (k, (cc, rad)) in cells.iter().enumerate() {
                if dot(c, *cc).clamp(-1.0, 1.0).acos() <= th + rad + 0.01 {
                    bins[k].push(ti as u32);
                }
            }
        }
        let n = size as usize;
        let mut texels = vec![[0.0f32; 3]; 6 * n * n];
        let mut cover = vec![0.0f32; 6 * n * n];
        for f in 0..6 {
            for y in 0..n {
                for x in 0..n {
                    let (mut sum, mut hits) = ([0.0f32; 3], 0u32);
                    for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let d = dir_of(f, (x as f32 + sx) / n as f32, (y as f32 + sy) / n as f32);
                        if let Some(c) = self.hit(&bins[cell_of(d)], d) {
                            for i in 0..3 {
                                sum[i] += c[i];
                            }
                            hits += 1;
                        }
                    }
                    let o = (f * n + y) * n + x;
                    if hits > 0 {
                        texels[o] = sum.map(|v| v / hits as f32);
                    }
                    cover[o] = hits as f32 / 4.0;
                }
            }
        }
        (texels, cover)
    }

    /// The color the sky shows along `d` (not unit): the last of `tris` (indices, listed order) the ray from the
    /// eye meets with a texel that is not clear.
    fn hit(&self, tris: &[u32], d: [f32; 3]) -> Option<[f32; 3]> {
        for &ti in tris.iter().rev() {
            let t = &self.tris[ti as usize];
            let [a, b, c] = t.dirs;
            let e1: [f32; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let e2: [f32; 3] = std::array::from_fn(|k| c[k] - a[k]);
            let p = cross3(d, e2);
            let det = dot(e1, p);
            if det.abs() < 1e-12 {
                continue;
            }
            let inv = 1.0 / det;
            let tv = a.map(|x| -x);
            let u = dot(tv, p) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = cross3(tv, e1);
            let v = dot(d, q) * inv;
            if v < 0.0 || u + v > 1.0 || dot(e2, q) * inv <= 0.0 {
                continue;
            }
            if let Some(col) = self.color(t, [1.0 - u - v, u, v]) {
                return Some(col);
            }
        }
        None
    }

    /// Legacy `sky_light`: per triangle its mean color (15 points) and solid angle; the direction above the horizon
    /// (2.5 degree steps) whose ~13 degree neighborhood is brightest.
    fn light(&self) -> Option<SkyLight> {
        let mut tris: Vec<([f32; 3], f32, f32, [f32; 3])> = Vec::new();
        for t in &self.tris {
            let Some(cen) = unit(std::array::from_fn(|r| {
                (t.dirs[0][r] + t.dirs[1][r] + t.dirs[2][r]) / 3.0
            })) else {
                continue;
            };
            let e1: [f32; 3] = std::array::from_fn(|r| t.dirs[1][r] - t.dirs[0][r]);
            let e2: [f32; 3] = std::array::from_fn(|r| t.dirs[2][r] - t.dirs[0][r]);
            let cr = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let area = dot(cr, cr).sqrt() / 2.0;
            let (mut s, mut n) = ([0.0f32; 3], 0);
            for a in 0..5 {
                for b in 0..(5 - a) {
                    let (fa, fb) = ((a as f32 + 1.0 / 3.0) / 5.0, (b as f32 + 1.0 / 3.0) / 5.0);
                    if let Some(c) = self.color(t, [1.0 - fa - fb, fa, fb]) {
                        for i in 0..3 {
                            s[i] += c[i];
                        }
                        n += 1;
                    }
                }
            }
            if n == 0 {
                continue;
            }
            let rgb = s.map(|x| x / n as f32);
            tris.push((cen, luma(rgb), area, rgb));
        }
        let wsum: f32 = tris.iter().map(|t| t.2).sum();
        if tris.is_empty() || wsum <= 0.0 {
            return None;
        }
        let mean = tris.iter().map(|t| t.1 * t.2).sum::<f32>() / wsum;
        let mut best: Option<SkyLight> = None;
        for ei in 0..=32 {
            let el = (2.5 * ei as f32).to_radians();
            for ai in 0..144 {
                let az = (2.5 * ai as f32).to_radians();
                let d = [el.cos() * az.sin(), el.sin(), el.cos() * az.cos()];
                let (mut s, mut ws, mut col) = (0.0f32, 0.0f32, [0.0f32; 3]);
                for (n, l, a, rgb) in &tris {
                    let c = dot(*n, d);
                    if c < 0.9 {
                        continue;
                    }
                    let k = ((c - 1.0) / 0.025).exp() * a;
                    s += k * l;
                    ws += k;
                    for i in 0..3 {
                        col[i] += k * rgb[i];
                    }
                }
                // a neighborhood mostly without sky does not count
                if ws < 0.02 {
                    continue;
                }
                let p = s / ws;
                if best.is_none_or(|b| p > b.peak) {
                    best = Some(SkyLight {
                        dir: d,
                        peak: p,
                        mean,
                        color: col.map(|x| x / ws),
                    });
                }
            }
        }
        best
    }

    /// Legacy `sky_spot`: the sky sampled every ~0.4 degrees within 35 degrees of `near`; of the brightest 0.5% of
    /// the samples, the one whose 1.5 degree neighborhood is brightest.
    fn spot(&self, near: [f32; 3]) -> Option<[f32; 3]> {
        const STEP: f32 = 0.007;
        let cos_near = 35f32.to_radians().cos();
        let mut smp: Vec<([f32; 3], f32)> = Vec::new();
        let ang = |a: [f32; 3], b: [f32; 3]| dot(a, b).clamp(-1.0, 1.0).acos();
        for t in &self.tris {
            if t.dirs.iter().all(|d| dot(*d, near) < cos_near - 0.2) {
                continue;
            }
            let d = t.dirs;
            let span = ang(d[0], d[1]).max(ang(d[1], d[2])).max(ang(d[0], d[2]));
            let n = ((span / STEP).ceil() as usize).clamp(1, 400);
            for a in 0..n {
                for b in 0..(n - a) {
                    let (fa, fb) = ((a as f32 + 1.0 / 3.0) / n as f32, (b as f32 + 1.0 / 3.0) / n as f32);
                    let w = [1.0 - fa - fb, fa, fb];
                    let q: [f32; 3] = std::array::from_fn(|r| d[0][r] * w[0] + d[1][r] * w[1] + d[2][r] * w[2]);
                    let Some(dq) = unit(q) else { continue };
                    if dot(dq, near) < cos_near || dq[1] < 0.0 {
                        continue;
                    }
                    if let Some(c) = self.color(t, w) {
                        smp.push((dq, luma(c)));
                    }
                }
            }
        }
        if smp.is_empty() {
            return None;
        }
        let mut order: Vec<usize> = (0..smp.len()).collect();
        order.sort_by(|&a, &b| smp[b].1.total_cmp(&smp[a].1).then(a.cmp(&b)));
        let cos_k = 1.5f32.to_radians().cos();
        let mut best: Option<([f32; 3], f32)> = None;
        for &i in order.iter().take((smp.len() / 200).max(1)) {
            let c = smp[i].0;
            let (mut s, mut n) = (0.0f32, 0u32);
            for (d, l) in &smp {
                if dot(*d, c) >= cos_k {
                    s += l;
                    n += 1;
                }
            }
            let m = s / n.max(1) as f32;
            if best.is_none_or(|b| m > b.1) {
                best = Some((c, m));
            }
        }
        best.map(|b| b.0)
    }
}

/// Legacy `sun`: at least 6 degrees up, the painted color at full brightness a third of the way to white, stronger
/// where the sky has a clear bright side.
fn glow(l: &SkyLight, night: bool) -> SkyGlow {
    let el = l.dir[1].asin().max(6f32.to_radians());
    let h = (l.dir[0] * l.dir[0] + l.dir[2] * l.dir[2]).sqrt().max(1e-6);
    let toward = [l.dir[0] / h * el.cos(), el.sin(), l.dir[2] / h * el.cos()];
    let mx = l.color.iter().copied().fold(0.0f32, f32::max).max(1e-3);
    let color = l.color.map(|c| 0.33 + 0.67 * c / mx);
    if night {
        let k = ((l.peak - l.mean) / 0.05).clamp(0.5, 1.0);
        SkyGlow {
            toward,
            color,
            halo: 0.06 * k,
            glow: 0.10 * k,
            horizon: 0.08,
        }
    } else {
        let k = ((l.peak - l.mean) / 0.2).clamp(0.4, 1.0);
        SkyGlow {
            toward,
            color,
            halo: 0.10 * k,
            glow: 0.10 * k,
            horizon: 0.06,
        }
    }
}

/// Legacy `flare`: only where the spot is clear (0.15 brighter than the whole sky, full from 0.30), the painted
/// color half way to white.
fn flare(l: &SkyLight, spot: [f32; 3]) -> Option<Flare> {
    let k = ((l.peak - l.mean - 0.15) / 0.15).clamp(0.0, 1.0);
    if k <= 0.0 {
        return None;
    }
    let mx = l.color.iter().copied().fold(0.0f32, f32::max).max(1e-3);
    Some(Flare {
        toward: spot,
        color: l.color.map(|c| 0.5 + 0.5 * c / mx),
        strength: k,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// The view

/// GT2's LOD distances times this.
pub const REACH: f32 = 3.0;
/// A section's curved mesh is drawn within this of its original's bounds, the original beyond.
pub const CURVE_REACH_M: f32 = 120.0;
/// The LOD fade's band round each limit: `L x (1 - FADE)` to `L x (1 + FADE)`.
pub const FADE: f32 = 0.15;

/// A placed item's facts for the view, gathered at load.
#[derive(Clone, Debug)]
pub(crate) struct Placed {
    pub item: usize,
    pub name: String,
    /// The mesh's name (a GT2 glow's carries its color).
    pub mesh: String,
    pub extras: String,
    pub origin: [f32; 3],
    pub bounds: ([f32; 3], [f32; 3]),
}

/// A level's range in GT2's LOD measure (meters times the view's LOD zoom).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Band {
    from: f32,
    to: f32,
    beyond: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// A track section's mesh: curved (with an original beside it: `flat` is its item) or the original.
    Section {
        section: u32,
        flat_of: Option<usize>,
    },
    Flat {
        section: u32,
        curved: usize,
    },
    /// A trackside instance (group, index) at one level.
    Object {
        group: u32,
        index: u32,
        band: Option<Band>,
    },
    /// Something of a section (its billboards, its glows).
    OfSection {
        section: u32,
    },
    /// A backdrop band at `radius` (its mesh's), seen as if `distance_radii` x the track's half diagonal away,
    /// shifted at most `max_deg` (across, up).
    Band {
        radius: f32,
        distance_radii: f32,
        max_deg: [f32; 2],
    },
}

#[derive(Clone, Copy, Debug)]
struct Fact {
    item: usize,
    role: Role,
    origin: [f32; 3],
    bounds: ([f32; 3], [f32; 3]),
}

/// An item, its origin and its box.
type PlacedBox = (usize, [f32; 3], ([f32; 3], [f32; 3]));

/// The frame's draw rules for a course's items.
#[derive(Clone, Debug, Default)]
pub struct CourseView {
    facts: Vec<Fact>,
    /// The track's center and half diagonal (the parallax bands' frame).
    track: Option<([f32; 3], f32)>,
    /// The items the night lamps light (the course's own faces; empty on a course without lamps).
    lit: Vec<usize>,
    /// Per camera section: the sections and the (group, index) instances left out.
    hide: Vec<Vec<u32>>,
    objects: Vec<Vec<[u32; 2]>>,
    /// The road triangles' centers and sections (the camera's section: the nearest's).
    road: Vec<([f32; 3], u32)>,
    /// Every world-placed item's box (not the camera-centered ones), for what the mirror cannot show.
    boxes: Vec<PlacedBox>,
}

/// `"section 012"`, `"section 012 flat"`, `"group 03 instance 007 ..."`, `"billboard 012.03"`, `"glow 012.03"`,
/// `"model billboard 03.007.02"`.
fn role_of(name: &str, extras: &str) -> Option<Role> {
    let num = |s: &str| s.parse::<u32>().ok();
    if let Some(r) = name.strip_prefix("section ") {
        let s = num(r.get(..3)?)?;
        return Some(if r[3..].trim() == "flat" {
            Role::Flat {
                section: s,
                curved: usize::MAX,
            }
        } else if r.len() == 3 {
            Role::Section {
                section: s,
                flat_of: None,
            }
        } else {
            Role::OfSection { section: s }
        });
    }
    if let Some(r) = name.strip_prefix("group ") {
        let group = num(r.get(..2)?)?;
        let index = num(r.get(2..)?.strip_prefix(" instance ")?.get(..3)?)?;
        return Some(Role::Object {
            group,
            index,
            band: band_of(extras),
        });
    }
    if let Some(r) = name.strip_prefix("model billboard ") {
        let mut p = r.split(['.', ' ']);
        let group = num(p.next()?)?;
        let index = num(p.next()?)?;
        return Some(Role::Object {
            group,
            index,
            band: band_of(extras),
        });
    }
    if name.starts_with("parallax ") {
        let at = extras.find("\"max_shift_deg\":[")? + 16;
        let rest = &extras[at..];
        let mut m = rest[..rest.find(']')?].split(',').map(|x| x.trim().parse::<f32>().ok());
        let max_deg = [m.next()??, m.next()??];
        let distance_radii = json_num(extras, "distance_radii")?;
        // the far band (at infinity) does not move
        if distance_radii <= 0.0 {
            return None;
        }
        return Some(Role::Band {
            radius: 0.0,
            distance_radii,
            max_deg,
        });
    }
    for pre in ["billboard ", "glow "] {
        if let Some(r) = name.strip_prefix(pre) {
            return Some(Role::OfSection {
                section: num(r.split('.').next()?)?,
            });
        }
    }
    None
}

/// The number after `"key":` in compact JSON.
fn json_num(s: &str, key: &str) -> Option<f32> {
    let at = s.find(&format!("\"{key}\":"))? + key.len() + 3;
    let rest = &s[at..];
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    rest[..end].trim().parse().ok()
}

/// `{"psx":{"lod":{"beyond":B,"from":X,...,"to":Y}}}` (GT2's trackside levels, meters).
fn band_of(extras: &str) -> Option<Band> {
    let lod = &extras[extras.find("\"lod\":")?..];
    Some(Band {
        from: json_num(lod, "from")?,
        to: json_num(lod, "to")?,
        beyond: lod.contains("\"beyond\":true"),
    })
}

fn box_distance(b: &([f32; 3], [f32; 3]), p: [f32; 3]) -> f32 {
    let d: [f32; 3] = std::array::from_fn(|k| (b.0[k] - p[k]).max(p[k] - b.1[k]).max(0.0));
    dot(d, d).sqrt()
}

impl CourseView {
    /// The view of a course's `placed` items with its draw tables and road (`physics`; None: no section rules).
    pub(crate) fn new(course: &Course, placed: &[Placed], physics: Option<&Physics>) -> CourseView {
        let mut facts: Vec<Fact> = placed
            .iter()
            .filter_map(|p| {
                role_of(&p.name, &p.extras).map(|mut role| {
                    if let Role::Band { radius, .. } = &mut role {
                        // the band's radius: its mesh's horizontal reach (the dome's median radius)
                        let (lo, hi) = p.bounds;
                        *radius = lo[0].abs().max(hi[0].abs()).max(lo[2].abs()).max(hi[2].abs());
                    }
                    Fact {
                        item: p.item,
                        role,
                        origin: p.origin,
                        bounds: p.bounds,
                    }
                })
            })
            .collect();
        // the track's bounds (its sections): the bands' center and half diagonal
        let mut tb: Option<([f32; 3], [f32; 3])> = None;
        for f in facts
            .iter()
            .filter(|f| matches!(f.role, Role::Section { .. } | Role::Flat { .. }))
        {
            let b = tb.get_or_insert(f.bounds);
            for k in 0..3 {
                b.0[k] = b.0[k].min(f.bounds.0[k]);
                b.1[k] = b.1[k].max(f.bounds.1[k]);
            }
        }
        let track = tb.map(|(lo, hi)| {
            let c: [f32; 3] = std::array::from_fn(|k| 0.5 * (lo[k] + hi[k]));
            let d: [f32; 3] = std::array::from_fn(|k| hi[k] - lo[k]);
            (c, 0.5 * dot(d, d).sqrt())
        });
        // pair each curved section with its original
        let flats: HashMap<u32, usize> = facts
            .iter()
            .enumerate()
            .filter_map(|(k, f)| match f.role {
                Role::Flat { section, .. } => Some((section, k)),
                _ => None,
            })
            .collect();
        let curved: HashMap<u32, usize> = facts
            .iter()
            .enumerate()
            .filter_map(|(k, f)| match f.role {
                Role::Section { section, .. } => Some((section, k)),
                _ => None,
            })
            .collect();
        for f in &mut facts {
            match &mut f.role {
                Role::Section { section, flat_of } => *flat_of = flats.get(section).copied(),
                Role::Flat { section, curved: c } => *c = curved.get(section).copied().unwrap_or(usize::MAX),
                _ => {}
            }
        }
        let draw = course.scene.as_ref().map(|s| &s.draw);
        let road = match (physics, draw) {
            (Some(ph), Some(d)) if !d.hide.is_empty() || !d.objects.is_empty() => ph
                .road_tris
                .iter()
                .zip(&ph.road_section)
                .filter_map(|(t, &s)| {
                    let p = t.map(|i| ph.road_points.get(i as usize).copied());
                    let p = [p[0]?, p[1]?, p[2]?];
                    let c: [f32; 3] = std::array::from_fn(|k| {
                        ((f64::from(p[0][k]) + f64::from(p[1][k]) + f64::from(p[2][k])) / 3.0 * ph.unit_m) as f32
                    });
                    Some((c, u32::from(s)))
                })
                .collect(),
            _ => Vec::new(),
        };
        let boxes = placed
            .iter()
            .filter(|p| !p.name.starts_with("parallax "))
            .map(|p| (p.item, p.origin, p.bounds))
            .collect();
        CourseView {
            facts,
            track,
            lit: Vec::new(),
            hide: draw.map(|d| d.hide.clone()).unwrap_or_default(),
            objects: draw.map(|d| d.objects.clone()).unwrap_or_default(),
            road,
            boxes,
        }
    }

    /// The course's faces take the night lamps' light (`on`: the course has lamps).
    pub(crate) fn light_faces(&mut self, on: bool) {
        self.lit = if on {
            self.facts
                .iter()
                .filter(|f| matches!(f.role, Role::Section { .. } | Role::Flat { .. } | Role::Object { .. }))
                .map(|f| f.item)
                .collect()
        } else {
            Vec::new()
        };
    }

    /// Whether the view has any rule (a course with none draws every item as it is).
    pub fn has_rules(&self) -> bool {
        !self.facts.is_empty()
    }

    /// The camera's route section: the section of the road triangle nearest the eye.
    pub fn camera_section(&self, eye: [f32; 3]) -> Option<u32> {
        self.road
            .iter()
            .map(|(c, s)| {
                let d: [f32; 3] = std::array::from_fn(|k| c[k] - eye[k]);
                (dot(d, d), *s)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }

    /// The share of item pixels each item draws from `camera` (1: all, 0: hidden, a fraction: in a LOD fade, the
    /// sign picking the side, as `DrawItem::door`), per item of a drawable of `n` items. `lod_zoom`: the view's
    /// LOD zoom (GT2's view+0x78 / 4096), `place`: the items' own transforms (an imported course's are moved).
    pub fn doors(&self, n: usize, camera: &Camera, lod_zoom: f32, place: impl Fn(usize) -> Option<Mat4>) -> Vec<f32> {
        self.frame(n, camera, lod_zoom, place).doors
    }

    /// The frame's view of a drawable of `n` items: [`CourseView::doors`] and the backdrop bands' moves.
    pub fn frame(&self, n: usize, camera: &Camera, lod_zoom: f32, place: impl Fn(usize) -> Option<Mat4>) -> ItemsView {
        let mut out = vec![1.0f32; n];
        let mut moves = Vec::new();
        let lamp = self.lit.iter().map(|&k| (k, LAMP_GROUND)).collect();
        if self.facts.is_empty() {
            return ItemsView {
                doors: out,
                moves,
                lamp,
            };
        }
        let eye = camera.eye;
        let s = self.camera_section(eye);
        let hidden_sections: &[u32] = s.and_then(|s| self.hide.get(s as usize)).map_or(&[], |v| v.as_slice());
        let hidden_objects: &[[u32; 2]] = s
            .and_then(|s| self.objects.get(s as usize))
            .map_or(&[], |v| v.as_slice());
        // the item's place now (moved courses): the facts are in the records' space, so the eye goes back to it
        // only when the place is the record's; a moved item takes its moved origin and keeps its box size
        let origin_of = |f: &Fact| -> [f32; 3] {
            match place(f.item) {
                Some(t) => [t[3][0], t[3][1], t[3][2]],
                None => f.origin,
            }
        };
        let shift_of = |f: &Fact| -> [f32; 3] {
            let o = origin_of(f);
            std::array::from_fn(|k| o[k] - f.origin[k])
        };
        let near_box = |f: &Fact| {
            let sh = shift_of(f);
            let b = (
                std::array::from_fn(|k| f.bounds.0[k] + sh[k]),
                std::array::from_fn(|k| f.bounds.1[k] + sh[k]),
            );
            box_distance(&b, eye)
        };
        for f in &self.facts {
            let Some(slot) = out.get_mut(f.item) else { continue };
            *slot = match f.role {
                Role::Section { section, flat_of } => {
                    if hidden_sections.contains(&section) {
                        0.0
                    } else {
                        match flat_of {
                            Some(k) if near_box(&self.facts[k]) > CURVE_REACH_M => 0.0,
                            _ => 1.0,
                        }
                    }
                }
                Role::Flat { section, curved } => {
                    if hidden_sections.contains(&section) {
                        0.0
                    } else if curved == usize::MAX || near_box(f) > CURVE_REACH_M {
                        1.0
                    } else {
                        0.0
                    }
                }
                Role::OfSection { section } => {
                    if hidden_sections.contains(&section) {
                        0.0
                    } else {
                        1.0
                    }
                }
                Role::Band {
                    radius,
                    distance_radii,
                    max_deg,
                } => {
                    if let Some((c, r)) = self.track {
                        moves.push((f.item, band_shift(c, eye, radius, distance_radii * r, max_deg)));
                    }
                    1.0
                }
                Role::Object { group, index, band } => {
                    if hidden_objects.contains(&[group, index]) {
                        0.0
                    } else {
                        match band {
                            None => 1.0,
                            Some(b) => {
                                let o = origin_of(f);
                                let d: [f32; 3] = std::array::from_fn(|k| o[k] - eye[k]);
                                lod_door(dot(d, d).sqrt() * lod_zoom / REACH, b)
                            }
                        }
                    }
                }
            };
        }
        ItemsView {
            doors: out,
            moves,
            lamp,
        }
    }
}

impl CourseView {
    /// The frame's view for the rear-view mirror: what [`CourseView::frame`] shows from `camera`, the whole
    /// course with its trackside objects and sky (GT2's mirror draws the track within about 100 m
    /// only), but the world-placed items wholly outside the mirror's narrow picture (`aspect`: its width / height),
    /// so the second picture stays cheap. `frame`: where an imported course's records are drawn.
    pub fn mirror_frame(
        &self,
        n: usize,
        camera: &Camera,
        (aspect, lod_zoom): (f32, f32),
        frame: Option<&Mat4>,
        place: impl Fn(usize) -> Option<Mat4>,
    ) -> ItemsView {
        let mut v = self.frame(n, camera, lod_zoom, place);
        if v.doors.len() < n {
            v.doors.resize(n, 1.0);
        }
        let view = camera.view();
        let to_view = frame.map_or(view, |f| mat4_mul(&view, f));
        let ty = (0.5 * camera.fov_y).tan();
        let tan = [ty * aspect, ty];
        for (item, _, b) in &self.boxes {
            if let Some(d) = v.doors.get_mut(*item)
                && outside(&to_view, b, tan)
            {
                *d = 0.0;
            }
        }
        v
    }
}

/// Whether the box `b` is wholly outside a centered picture: `to_view` takes it to the camera's space (it looks along
/// -z), `tan` the picture's half width and height at distance 1. The box is taken wider by half its width, for the
/// billboards that turn to the eye.
fn outside(to_view: &Mat4, b: &([f32; 3], [f32; 3]), tan: [f32; 2]) -> bool {
    let wide = 0.5 * (b.1[0] - b.0[0]).max(b.1[2] - b.0[2]);
    let (lo, hi) = ([b.0[0] - wide, b.0[1], b.0[2] - wide], [b.1[0] + wide, b.1[1], b.1[2] + wide]);
    // all corners past one side: behind the eye, right, left, over, under
    let mut past = [true; 5];
    for k in 0..8 {
        let p = mat4_transform_point(to_view, std::array::from_fn(|a| if k >> a & 1 == 0 { lo[a] } else { hi[a] }));
        let d = -p[2];
        let here = [d < 0.0, p[0] > tan[0] * d, -p[0] > tan[0] * d, p[1] > tan[1] * d, -p[1] > tan[1] * d];
        for (all, h) in past.iter_mut().zip(here) {
            *all &= h;
        }
    }
    past.contains(&true)
}

/// A frame's view of a drawable's items.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemsView {
    /// Per item, as `DrawItem::door` (shorter than the items: the rest drawn whole).
    pub doors: Vec<f32>,
    /// Camera-centered items moved off the eye by an offset (backdrop bands).
    pub moves: Vec<(usize, [f32; 3])>,
    /// Items the night lamps light, and how much (`DrawItem::lamp`).
    pub lamp: Vec<(usize, f32)>,
}

/// A night course's lamps: each of its glows over the ground (the highest road face under
/// it, else on rings of 3, 6 and 10 m round it), straight down; glows within 0.75 m of another are one lamp; less
/// than 2 m (lights on a wall) or more than 18 m (towers) over the ground give none. The color: the glow's own
/// (GT2's mesh name `glow BBGGRR`, else white) at full brightness, 15% of the way to white.
pub(crate) fn course_lamps(placed: &[Placed], physics: Option<&Physics>) -> Vec<Lamp> {
    let Some(ph) = physics else { return Vec::new() };
    let pts: Vec<[f32; 3]> = ph
        .road_points
        .iter()
        .map(|p| p.map(|v| (f64::from(v) * ph.unit_m) as f32))
        .collect();
    let tris = ph.road_tris.iter().filter_map(|t| {
        let a = pts.get(t[0] as usize)?;
        let b = pts.get(t[1] as usize)?;
        let c = pts.get(t[2] as usize)?;
        Some([*a, *b, *c])
    });
    // the road in 8 m cells; a point on a triangle's edge is on it
    let road = RoadCells::new(8.0, None, tris);
    let inside = Inside { flat: 1e-9, edge: Edge::AtLeast(0.0) };
    // the height of the highest road face under (x, z) below `top`
    let under = |x: f32, z: f32, top: f32| -> Option<f32> {
        let mut best: Option<f32> = None;
        for y in road.over(x, z, inside).map(|h| h.y) {
            if y < top && best.is_none_or(|b| y > b) {
                best = Some(y);
            }
        }
        best
    };
    let mut out: Vec<Lamp> = Vec::new();
    for p in placed.iter().filter(|p| p.name.starts_with("glow ")) {
        let at = p.origin;
        if out.iter().any(|l| {
            let d: [f32; 3] = std::array::from_fn(|k| l.at[k] - at[k]);
            dot(d, d) < 0.75 * 0.75
        }) {
            continue;
        }
        let ground = under(at[0], at[2], at[1]).or_else(|| {
            [3.0f32, 6.0, 10.0].iter().find_map(|&r| {
                (0..8)
                    .filter_map(|k| {
                        let a = k as f32 * std::f32::consts::FRAC_PI_4;
                        under(at[0] + r * a.cos(), at[2] + r * a.sin(), at[1])
                    })
                    .max_by(f32::total_cmp)
            })
        });
        let Some(g) = ground else { continue };
        let height = at[1] - g;
        if !(2.0..=18.0).contains(&height) {
            continue;
        }
        let rgb = p
            .mesh
            .strip_prefix("glow ")
            .and_then(|h| u32::from_str_radix(h.trim(), 16).ok())
            .map_or([1.0; 3], |c| {
                [c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF].map(|v| v as f32 / 255.0)
            });
        let mx = rgb.iter().copied().fold(0.0f32, f32::max).max(1e-3);
        out.push(Lamp {
            at,
            height,
            color: rgb.map(|c| 0.15 + 0.85 * c / mx),
            fade: 1.0,
        });
    }
    out
}

/// A band's offset from the eye: a band of radius `r` moved by `(C - P) r / D` is seen as a
/// band of radius `D` round the track's center `C`; the angle eased (tanh) into at most `max_deg` across and up.
fn band_shift(c: [f32; 3], eye: [f32; 3], r: f32, d: f32, max_deg: [f32; 2]) -> [f32; 3] {
    if d <= 0.0 || r <= 0.0 {
        return [0.0; 3];
    }
    let v: [f32; 3] = std::array::from_fn(|k| c[k] - eye[k]);
    let h = (v[0] * v[0] + v[2] * v[2]).sqrt();
    let ease = |a: f32, m: f32| if m > 0.0 { m * (a / m).tanh() } else { 0.0 };
    let across = ease(h / d, max_deg[0].to_radians());
    let up = ease(v[1] / d, max_deg[1].to_radians());
    let (dx, dz) = if h > 1e-6 { (v[0] / h, v[2] / h) } else { (0.0, 0.0) };
    [dx * across * r, up * r, dz * across * r]
}

/// A level's share at GT2 LOD measure `m`: coming in over `[from x (1 - FADE), from x (1 + FADE))` (the share
/// growing), going out over the same band round `to` (the other pixels), unless it is the farthest (`beyond`).
fn lod_door(m: f32, b: Band) -> f32 {
    let band = |l: f32| ((m - l * (1.0 - FADE)) / (2.0 * FADE * l)).clamp(0.0, 1.0);
    // coming in (a level from 0 is always in)
    let s_in = if b.from > 0.0 { band(b.from) } else { 1.0 };
    // going out: the share that stays is 1 - band(to)
    let s_out = if b.beyond { 1.0 } else { 1.0 - band(b.to) };
    if s_in <= 0.0 || s_out <= 0.0 {
        return 0.0;
    }
    if s_in >= 1.0 && s_out >= 1.0 {
        return 1.0;
    }
    // the side with fewer pixels wins where the two bands overlap
    if s_in <= s_out {
        s_in
    } else {
        // the pixels at or over the threshold `1 - s_out`: the complement of the level coming in at `to`
        let c = 1.0 - s_out;
        if c <= 0.0 { 1.0 } else { -c }
    }
}

#[cfg(test)]
mod tests;
