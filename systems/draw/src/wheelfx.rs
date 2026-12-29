//! Wheel effects (WHEELFX): tire smoke on tarmac and dust on dirt, gravel, sand and grass,
//! drawn the same way for every car on every title's course. This module is the drawing half: the puff record the
//! race's effect pool hands the picture ([`Puff`]), the cloud images (made in code: no title's art is read), and the
//! puffs as soft, camera-facing, premultiplied-alpha sprites ([`WheelFxDraw::items`]). The pool itself (spawning
//! from the physics' wheels, read only) is the game's (`game::wheel_fx`).
//!
//! * **Smoke**: light gray, thinner and quicker (GT3 / GT4's tarmac type: start size 0.3 m, growth 2.4 m/s, rise
//!   0.9 m/s), alpha blended rather than GT2's additive white so it does not glow over a dark road.
//! * **Dust**: brownish-gray (a soft, warm cloud
//!   billowing behind the wheels and lingering), bigger, slower and longer-lived (GT3 / GT4's dirt type: size 0.7 m,
//!   growth 3.0 m/s, rise 0.15 m/s).
//! * **Snow**: on a snow course (GT4's course type 3) the dirt sprays snow instead: very light blue-gray, the dust's
//!   clouds with GT4's snow row (growth 4.0 m/s, rise 0.5 m/s, pulled down at half of gravity).
//!
//! Render only: nothing here is read by the game's state.

use engine_render::{
    AlphaMode, BlendMode, Camera, Cull, DrawItem, Filter, Image, Mat4, MaterialDesc, MeshData, MeshId, Range,
    RenderError, Renderer, Vertex, VertexColorMode, Wrap,
};

/// What a puff is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PuffKind {
    /// Tire smoke (tarmac, kerbs).
    #[default]
    Smoke,
    /// Dust (dirt, off road, gravel and sand, grass).
    Dust,
    /// Snow spray (dirt on a snow course: GT4's snow row 11; drawn with the dust's clouds).
    Snow,
}

/// One puff as the picture draws it: its state at the last two ticks (the picture blends them by its alpha, as the
/// cars), its color and image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Puff {
    pub kind: PuffKind,
    /// The center (draw space, meters) at the tick before and at the newest tick.
    pub at: [[f32; 3]; 2],
    /// The radius, meters, then and now.
    pub radius: [f32; 2],
    /// The coverage (0..1), then and now (a puff born on the newest tick has 0 before: it fades in).
    pub cover: [f32; 2],
    /// The turn on the screen, radians, then and now.
    pub angle: [f32; 2],
    /// Its color (linear 0..1, before the light).
    pub color: [f32; 3],
    /// Which of the kind's four images.
    pub image: u8,
}

impl Puff {
    /// The puff at `alpha` between its two ticks: center, radius, coverage, turn.
    pub fn at(&self, alpha: f32) -> ([f32; 3], f32, f32, f32) {
        let t = alpha.clamp(0.0, 1.0);
        let l = |a: f32, b: f32| a + (b - a) * t;
        (
            core::array::from_fn(|k| l(self.at[0][k], self.at[1][k])),
            l(self.radius[0], self.radius[1]),
            l(self.cover[0], self.cover[1]),
            l(self.angle[0], self.angle[1]),
        )
    }
}

/// The smoke's color: light gray (GT2's smoke image is a neutral gray, drawn additive; here a light gray covers).
pub const SMOKE_COLOR: [f32; 3] = [0.86, 0.86, 0.87];
/// The dust's colors by the ground it comes off: legacy's brownish-gray dust ("keep the dust
/// the brownish/grey dust"). Dirt and off road; gravel and sand a little grayer and lighter;
/// grass a duller, greener brown.
pub const DUST_COLOR: [f32; 3] = [0.62, 0.54, 0.44];
pub const GRAVEL_DUST_COLOR: [f32; 3] = [0.66, 0.62, 0.56];
pub const GRASS_DUST_COLOR: [f32; 3] = [0.55, 0.52, 0.42];
/// The snow spray's color: white with a little blue (GT4's own snow courses store about white for the dirt kind's
/// puffs, Env0 +0x4D0 kind 4: Chamonix (1.0, 0.98, 0.96), Ice Arena (1.0, 0.99, 1.0)); a touch under white so the
/// light and the frame's exposure do not burn it out.
pub const SNOW_COLOR: [f32; 3] = [0.93, 0.95, 0.98];
/// The light on the puffs by the course's time of day (day 1, dusk 0.9, night 0.8 of GT2's
/// brightness; here the puffs are not added light, so night takes them further down).
pub const LIGHT_DAY: f32 = 1.0;
pub const LIGHT_DUSK: f32 = 0.85;
pub const LIGHT_NIGHT: f32 = 0.45;
/// Near the camera a puff fades out (camera depth, meters: gone at the first, whole at the second), so a puff
/// drifting past the lens is no blot; past `FAR_M` none is drawn.
pub const NEAR_M: [f32; 2] = [0.4, 1.6];
pub const FAR_M: f32 = 160.0;
/// A puff is drawn pulled this share of its radius toward the camera, so the road under a puff that rests on it
/// does not cut it in half.
pub const PULL: f32 = 0.5;
/// The sprites' height over their width.
pub const FLAT: f32 = 0.85;
/// The cloud images: texels a side of one image (four in a 2 x 2 sheet per kind).
pub const IMAGE: u32 = 64;

/// The puffs' sprites on a renderer: per kind a material (its sheet of four images) and four quads.
#[derive(Clone, Debug)]
pub struct WheelFxDraw {
    /// Per kind (smoke, dust) its four images' quads.
    quads: Vec<[MeshId; 4]>,
}

impl WheelFxDraw {
    /// Makes the two cloud sheets, their materials and the quads on `r` (once per race picture).
    pub fn new(r: &mut dyn Renderer) -> Result<WheelFxDraw, RenderError> {
        let mut quads: Vec<[MeshId; 4]> = Vec::with_capacity(2);
        for kind in [PuffKind::Smoke, PuffKind::Dust] {
            let tex = r.create_texture(&cloud_sheet(kind), true)?;
            let mat = r.create_material(&MaterialDesc {
                texture: Some(tex),
                filter: Filter::Linear,
                wrap: [Wrap::Clamp; 2],
                alpha: AlphaMode::Blend {
                    mode: BlendMode::Premultiplied,
                    stp: false,
                },
                vertex_color: VertexColorMode::Ignore,
                cull: Cull::None,
                depth_write: Some(false),
                lit: false,
                ..MaterialDesc::default()
            })?;
            quads.push([
                r.create_mesh(&quad(0, mat))?,
                r.create_mesh(&quad(1, mat))?,
                r.create_mesh(&quad(2, mat))?,
                r.create_mesh(&quad(3, mat))?,
            ]);
        }
        Ok(WheelFxDraw { quads })
    }

    /// The draws of `puffs` at `alpha` between their two ticks, seen by `camera`, in a frame of `exposure`, under
    /// `light` (0..1, [`light_of`]). Each puff is one camera-facing quad: its tint is its color times the light times
    /// its coverage (the sheets are premultiplied), its alpha the coverage; the tint's color is divided by the frame's
    /// exposure, so the puff shows its own color whatever the course's frame scale.
    pub fn items(&self, puffs: &[Puff], alpha: f32, camera: &Camera, exposure: f32, light: f32) -> Vec<DrawItem> {
        let Some((right, up, fwd)) = camera_axes(camera) else {
            return Vec::new();
        };
        let ex = if exposure.is_finite() && exposure > 0.0 {
            1.0 / exposure
        } else {
            1.0
        };
        let eye = camera.eye;
        let mut out = Vec::with_capacity(puffs.len());
        for p in puffs {
            let (c, r, cover, ang) = p.at(alpha);
            if cover <= 0.002 || r <= 0.0 {
                continue;
            }
            let d = [c[0] - eye[0], c[1] - eye[1], c[2] - eye[2]];
            let z = d[0] * fwd[0] + d[1] * fwd[1] + d[2] * fwd[2];
            if !(0.05..FAR_M).contains(&z) {
                continue;
            }
            // pulled toward the eye (along the line of sight), kept in front of the near plane
            let k = ((z - PULL * r) / z).max(0.3);
            let o = [eye[0] + d[0] * k, eye[1] + d[1] * k, eye[2] + d[2] * k];
            let rz = r * k;
            let near = smoothstep(NEAR_M[0], NEAR_M[1], z * k);
            let a = (cover * near).clamp(0.0, 1.0);
            if a <= 0.002 {
                continue;
            }
            let (s, co) = ang.sin_cos();
            let ax: [f32; 3] = core::array::from_fn(|i| (right[i] * co + up[i] * s) * rz);
            let ay: [f32; 3] = core::array::from_fn(|i| (up[i] * co - right[i] * s) * rz * FLAT);
            let transform: Mat4 = [
                [ax[0], ax[1], ax[2], 0.0],
                [ay[0], ay[1], ay[2], 0.0],
                [fwd[0], fwd[1], fwd[2], 0.0],
                [o[0], o[1], o[2], 1.0],
            ];
            let kind = match p.kind {
                PuffKind::Smoke => 0,
                PuffKind::Dust | PuffKind::Snow => 1,
            };
            let l = light * a * ex;
            let Some(q) = self.quads.get(kind) else { continue };
            out.push(DrawItem {
                tint: [p.color[0] * l, p.color[1] * l, p.color[2] * l, a],
                ..DrawItem::new(q[usize::from(p.image & 3)], transform)
            });
        }
        out
    }
}

/// The light on the puffs at `time` ([`LIGHT_DAY`], [`LIGHT_DUSK`], [`LIGHT_NIGHT`]).
pub fn light_of(time: ovol::models::records::course::TimeOfDay) -> f32 {
    use ovol::models::records::course::TimeOfDay;
    match time {
        TimeOfDay::Day => LIGHT_DAY,
        TimeOfDay::Dusk => LIGHT_DUSK,
        TimeOfDay::Night => LIGHT_NIGHT,
    }
}

/// The camera's right, up and forward (unit; None for a camera with no direction).
fn camera_axes(c: &Camera) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
    let f = normalized([c.target[0] - c.eye[0], c.target[1] - c.eye[1], c.target[2] - c.eye[2]])?;
    let right = normalized(cross(f, c.up))?;
    let up = cross(right, f);
    Some((right, up, f))
}

/// Image `i` (0..3) of a sheet as a unit quad centered on the origin in the plane z = 0 (x, y from -1 to 1).
fn quad(i: usize, material: engine_render::MaterialId) -> MeshData {
    let (u0, v0) = ((i % 2) as f32 * 0.5, (i / 2) as f32 * 0.5);
    let p = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    let vertices = p
        .iter()
        .map(|q| Vertex {
            position: [q[0], q[1], 0.0],
            normal: [0.0, 0.0, 1.0],
            // a half texel inside the image's quarter, so the linear filter never reads its neighbor
            uv: [
                u0 + (0.5 + q[0] * (0.5 - 1.0 / IMAGE as f32)) * 0.5,
                v0 + (0.5 - q[1] * (0.5 - 1.0 / IMAGE as f32)) * 0.5,
            ],
            color: [255; 4],
        })
        .collect();
    MeshData {
        vertices,
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![Range {
            first: 0,
            count: 6,
            material,
        }],
    }
}

/// A kind's sheet: four cloud images in a 2 x 2 grid, premultiplied (white times coverage), coverage 0 at every
/// image's edge. Smoke: a soft round puff with a light texture; dust: overlapping lobes broken by a coarser noise
/// (round lobes, value noise, lighter on top).
pub fn cloud_sheet(kind: PuffKind) -> Image {
    let n = IMAGE;
    let w = 2 * n;
    let mut rgba = vec![0u8; (w * w * 4) as usize];
    for i in 0..4u32 {
        let (ox, oy) = ((i % 2) * n, (i / 2) * n);
        let lobes = lobes(kind, i);
        for y in 0..n {
            for x in 0..n {
                let u = (x as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let a = cloud(kind, i, &lobes, u, v);
                // lighter on top (v < 0 is the image's top row): a little shade under the cloud
                let shade = 0.88 + 0.12 * (0.5 - 0.5 * v).clamp(0.0, 1.0);
                let o = (((oy + y) * w + ox + x) * 4) as usize;
                let c = (a * shade * 255.0).round() as u8;
                rgba[o..o + 4].copy_from_slice(&[c, c, c, (a * 255.0).round() as u8]);
            }
        }
    }
    Image {
        width: w,
        height: w,
        rgba,
    }
}

/// An image's lobes (center u, v and radius), placed from a fixed seed.
fn lobes(kind: PuffKind, i: u32) -> Vec<[f32; 3]> {
    let (count, spread, size) = match kind {
        PuffKind::Smoke => (4, 0.22, [0.5, 0.65]),
        PuffKind::Dust | PuffKind::Snow => (7, 0.34, [0.28, 0.46]),
    };
    (0..count)
        .map(|k| {
            let h = |s: u32| unit(hash3(i + 17 * (kind as u32), k, s));
            let ang = h(1) * std::f32::consts::TAU;
            let d = spread * h(2).sqrt();
            [d * ang.cos(), d * ang.sin(), size[0] + (size[1] - size[0]) * h(3)]
        })
        .collect()
}

/// The coverage at (u, v) of image `i` (both -1..1): the lobes' union, a noise over it, faded to 0 before the edge.
fn cloud(kind: PuffKind, i: u32, lobes: &[[f32; 3]], u: f32, v: f32) -> f32 {
    let mut a = 0.0f32;
    for l in lobes {
        let d = ((u - l[0]).powi(2) + (v - l[1]).powi(2)).sqrt() / l[2];
        // a soft lobe: 1 at its center, 0 at its radius
        let s = (1.0 - d * d).max(0.0);
        a = 1.0 - (1.0 - a) * (1.0 - s * s * (3.0 - 2.0 * s));
    }
    let (scale, depth) = match kind {
        PuffKind::Smoke => (3.0, 0.25),
        PuffKind::Dust | PuffKind::Snow => (5.0, 0.45),
    };
    let nz = 0.6 * value_noise(i, u * scale, v * scale) + 0.4 * value_noise(i + 8, u * scale * 2.1, v * scale * 2.1);
    let a = a * (1.0 - depth + depth * nz);
    // nothing near the image's edge (the quad's border never shows)
    let r = (u * u + v * v).sqrt();
    let peak = match kind {
        PuffKind::Smoke => 0.8,
        PuffKind::Dust | PuffKind::Snow => 0.85,
    };
    (a * (1.0 - smoothstep(0.75, 0.98, r)) * peak).clamp(0.0, 1.0)
}

/// A smooth value noise in 0..1 on the integer lattice, seeded by `seed`.
fn value_noise(seed: u32, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let at = |dx: i32, dy: i32| unit(hash3(seed, (x0 as i32 + dx) as u32, (y0 as i32 + dy) as u32));
    let a = at(0, 0) + (at(1, 0) - at(0, 0)) * sx;
    let b = at(0, 1) + (at(1, 1) - at(0, 1)) * sx;
    a + (b - a) * sy
}

/// A 32-bit hash of three words (a fixed mix: the same on every machine).
pub fn hash3(a: u32, b: u32, c: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ c.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// A hash as a number in 0..1.
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalized(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    (l.is_finite() && l > 1e-6).then(|| a.map(|v| v / l))
}

#[cfg(test)]
mod tests;
