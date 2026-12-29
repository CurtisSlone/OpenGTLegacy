//! The car shadow (CARSHADOW): one effect for every car of every title, in place of the
//! titles' own shadows (GT2's shadow part, GT3 / GT4's contact shadow part and GT4's light-shadow hull, which the race
//! no longer draws). Two parts, both drawn as a multiply over what is under them (`BlendMode::Multiply`: a factor of
//! 1 leaves the road as it is, so shadows that overlap need no order):
//!
//! * **The contact shadow**, always on (day, dusk, night, tunnels): a soft image of the car's footprint (the body's
//!   box with a rounded, soft edge, a little more under each tire) made once per car at load ([`Footprint`]). It
//!   lies on the road under each tire: the footprint is cut into four wedges from its center through the four tire
//!   contacts, and each wedge is placed by the center and its two contacts (one affine map per wedge, the wedges
//!   agreeing on their shared edges), so the shadow bends with the road under each wheel (a slope, one wheel on a
//!   kerb) and neither floats nor sinks.
//! * **The sun shadow**, by day and at dusk ([`ShadowSun`]): the car's own shape cast along the course's sun
//!   ([`crate::SkyLight`]'s, the one that lights the car). Each frame the car's items are flattened onto the road's
//!   plane under the car along the sun and drawn from straight above into a small mask (a projected silhouette, so
//!   the shape is exact whatever the car, its level or its wheels' pose), the mask blurred by eight offset taps
//!   (the soft edge), and a grid over the shadow's box multiplies the road by it: each grid point is moved from the
//!   plane along the sun's light onto the course's road data, so the shadow lies on the road past the plane (a
//!   crest, a dip, a kerb) instead of floating over it or being cut by it (SHADOWSLOPE). Its strength is the sky light's
//!   shade (what the shaded side keeps: [`crate::FLOOR_SHARE`] of the open light) times the car's sun-shade factor
//!   F ([`crate::RaceCarLight::sun_shade`], 1 in the open; S6 feeds it from the road's shade data).
//!
//! Why a projected silhouette and not a shadow map: the road is drawn by each title's own materials, so sampling a
//! shadow map there would touch every course material's shader; the silhouette needs only a mask per car and one
//! grid, and the road under a car is all a car shadow lies on. It casts onto the road only (not onto walls or other
//! cars).

use engine_render::{
    AlphaMode, BlendMode, Camera, Cull, DrawItem, Filter, Frame, Image, Layer, Light, Mat4, MaterialDesc, MaterialId,
    MeshData, MeshId, Range, RenderError, Renderer, TargetId, Vertex, VertexColorMode, Wrap, mat4_mul,
    mat4_transform_point,
};

use crate::carlight::RaceCarLight;
use crate::skylight::SunSource;

/// The contact shadow's darkness under the body (0 none, 1 black): the road there keeps 1 minus this.
pub const CONTACT_DARKNESS: f32 = 0.75;
/// What each tire adds to it (a Gaussian of [`TIRE_SIGMA_M`] at the tire's contact).
pub const TIRE_DARKNESS: f32 = 0.2;
/// The contact shadow's darkest.
pub const CONTACT_MAX: f32 = 0.9;
/// The tires' Gaussian, meters.
pub const TIRE_SIGMA_M: f32 = 0.16;
/// The body edge's penumbra: full darkness this far inside the body's outline, none this far outside, meters.
pub const CONTACT_EDGE_M: (f32, f32) = (0.1, 0.5);
/// The footprint image's margin around the body (white there), meters.
pub const CONTACT_MARGIN_M: f32 = 0.7;
/// How far over the road both shadows lie, meters (GT3's shadows are lifted 2 cm; the draw layer does the rest).
pub const SHADOW_LIFT_M: f32 = 0.02;
/// The draw layer of both shadows (over the road and its decals).
pub const SHADOW_LAYER: i8 = 4;
/// The sun shadow mask's size, texels (square; the mask covers the shadow's box, about 5 cm a texel).
pub const MASK_SIZE: u32 = 128;
/// The sun shadow's blur radius, meters (eight taps: four at this radius, four at half of it).
pub const SUN_BLUR_M: f32 = 0.12;
/// The farthest a car's sun shadow is drawn from the eye, meters (past it the cast shape outside the contact shadow
/// is a few pixels; each sun shadow costs two small offscreen draws, about 3.5 ms on a software adapter).
pub const SUN_SHADOW_REACH_M: f32 = 40.0;
/// The least height of the sun over the road's plane (the cosine to its normal) that casts a sun shadow.
pub const SUN_MIN_UP: f32 = 0.2;

/// How far the blur quads reach past the shadow's box (a share of its size), so a shifted tap still covers it.
const BLUR_PAD: f32 = 0.25;
/// The mask camera's height over the plane, meters (a perspective camera onto a flat plane maps it exactly).
const MASK_EYE_M: f32 = 100.0;
/// The sun shadow's grid on the road: cells a side (two triangles a cell, each placed on the road by its corners).
pub const SUN_GRID: usize = 8;
/// How far a grid point may move from the road's plane under the car onto the road, meters: past it (a wall's top,
/// a road on another level) the point stays on the plane.
pub const SUN_ROAD_REACH_M: f32 = 0.5;
/// How far under the plane the road may fall before a grid point follows it, meters: the road data's height is the
/// drawn road's give or take a few centimeters (GT4 Assisi's physics road ripples about 5 cm across the street), and a
/// point under the drawn road would cut the shadow there; past this the point follows the road (less this), so a road
/// falling away (a crest, a dip behind the car) is still followed without a jump.
pub const SUN_ROAD_SLACK_M: f32 = 0.06;

/// A car's shape on the ground, in its own frame (x right, y up, z along), meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    /// The body's box (the wheels included).
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Each tire's contact (x, z), in GT2's wheel order (front left, front right, rear left, rear right).
    pub wheels: [[f32; 2]; 4],
}

impl Footprint {
    /// The footprint of a body box with its tires at `wheels`; None for a box that is empty or not a number. Tires
    /// that do not sit around the box's center (fewer than four, or not one on each side and end) are put at the
    /// box's corners, a sixth of its size in.
    pub fn new(min: [f32; 3], max: [f32; 3], wheels: Option<[[f32; 2]; 4]>) -> Option<Footprint> {
        if !(0..3).all(|a| min[a].is_finite() && max[a].is_finite() && max[a] > min[a]) {
            return None;
        }
        let inset = |a: usize, hi: bool| {
            let q = (max[a] - min[a]) / 6.0;
            if hi { max[a] - q } else { min[a] + q }
        };
        let corners = [
            [inset(0, false), inset(2, false)],
            [inset(0, true), inset(2, false)],
            [inset(0, false), inset(2, true)],
            [inset(0, true), inset(2, true)],
        ];
        let wheels = wheels.filter(|w| ring_ok(&ring(w))).unwrap_or(corners);
        let mut fp = Footprint { min, max, wheels };
        for w in &wheels {
            fp.min[0] = fp.min[0].min(w[0]);
            fp.max[0] = fp.max[0].max(w[0]);
            fp.min[2] = fp.min[2].min(w[1]);
            fp.max[2] = fp.max[2].max(w[1]);
        }
        Some(fp)
    }

    /// The image's rectangle (x0, z0, x1, z1): the box and the margin.
    pub fn rect(&self) -> [f32; 4] {
        [
            self.min[0] - CONTACT_MARGIN_M,
            self.min[2] - CONTACT_MARGIN_M,
            self.max[0] + CONTACT_MARGIN_M,
            self.max[2] + CONTACT_MARGIN_M,
        ]
    }

    /// The center of the tires' contacts (x, z).
    pub fn centre(&self) -> [f32; 2] {
        let mut c = [0.0; 2];
        for w in &self.wheels {
            c[0] += w[0] / 4.0;
            c[1] += w[1] / 4.0;
        }
        c
    }

    /// The contact shadow's darkness at (x, z) (0 none .. [`CONTACT_MAX`]).
    pub fn darkness(&self, x: f32, z: f32) -> f32 {
        // the body's outline: a rounded rectangle a little inside the box
        let (cx, cz) = ((self.min[0] + self.max[0]) / 2.0, (self.min[2] + self.max[2]) / 2.0);
        let (hx, hz) = (
            ((self.max[0] - self.min[0]) / 2.0 - 0.05).max(0.05),
            ((self.max[2] - self.min[2]) / 2.0 - 0.05).max(0.05),
        );
        let r = (hx.min(hz) * 0.5).min(0.35);
        let (qx, qz) = ((x - cx).abs() - (hx - r), (z - cz).abs() - (hz - r));
        let d = qx.max(0.0).hypot(qz.max(0.0)) + qx.max(qz).min(0.0) - r;
        let body = CONTACT_DARKNESS * (1.0 - smoothstep(-CONTACT_EDGE_M.0, CONTACT_EDGE_M.1, d));
        let tires: f32 = self
            .wheels
            .iter()
            .map(|w| {
                let q = (x - w[0]).powi(2) + (z - w[1]).powi(2);
                TIRE_DARKNESS * (-q / (2.0 * TIRE_SIGMA_M * TIRE_SIGMA_M)).exp()
            })
            .sum();
        (body + tires).clamp(0.0, CONTACT_MAX)
    }

    /// The contact shadow's image over [`Footprint::rect`] (rows along z, from z0; columns along x, from x0): each
    /// texel 1 minus the darkness (the factor the road is multiplied by), alpha full.
    pub fn image(&self, width: u32, height: u32) -> Image {
        let [x0, z0, x1, z1] = self.rect();
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for j in 0..height {
            let z = z0 + (z1 - z0) * (j as f32 + 0.5) / height as f32;
            for i in 0..width {
                let x = x0 + (x1 - x0) * (i as f32 + 0.5) / width as f32;
                let v = ((1.0 - self.darkness(x, z)) * 255.0).round().clamp(0.0, 255.0) as u8;
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Image { width, height, rgba }
    }

    /// The four wedges of the footprint's rectangle, from its center through the tires taken around (front left,
    /// front right, rear right, rear left): each its two tires' indices and its polygon (x, z), convex.
    pub fn wedges(&self) -> Vec<([usize; 2], Vec<[f32; 2]>)> {
        let [x0, z0, x1, z1] = self.rect();
        let rect = vec![[x0, z0], [x1, z0], [x1, z1], [x0, z1]];
        let c = self.centre();
        let order = RING;
        (0..4)
            .map(|k| {
                let (i, j) = (order[k], order[(k + 1) % 4]);
                let (a, b) = (self.wheels[i], self.wheels[j]);
                let s = cross2(sub2(a, c), sub2(b, c)).signum();
                // keep the side of ray c->a toward b, and the side of ray c->b toward a
                let p = clip(&rect, c, a, s);
                let p = clip(&p, c, b, -s);
                ([i, j], p)
            })
            .collect()
    }
}

/// The tires taken around the footprint.
const RING: [usize; 4] = [0, 1, 3, 2];

fn ring(w: &[[f32; 2]; 4]) -> [[f32; 2]; 4] {
    RING.map(|k| w[k])
}

/// Whether four points taken in order make a convex quadrilateral turning one way (every wedge from its center
/// under half a turn).
fn ring_ok(p: &[[f32; 2]; 4]) -> bool {
    let turns: Vec<f32> = (0..4)
        .map(|k| cross2(sub2(p[(k + 1) % 4], p[k]), sub2(p[(k + 2) % 4], p[(k + 1) % 4])))
        .collect();
    turns.iter().all(|t| *t > 1e-4) || turns.iter().all(|t| *t < -1e-4)
}

fn sub2(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `poly` cut to the side of the line from `c` through `a` where `s x cross(a - c, p - c) >= 0`.
fn clip(poly: &[[f32; 2]], c: [f32; 2], a: [f32; 2], s: f32) -> Vec<[f32; 2]> {
    let side = |p: [f32; 2]| s * cross2(sub2(a, c), sub2(p, c));
    let mut out = Vec::with_capacity(poly.len() + 2);
    for k in 0..poly.len() {
        let (p, q) = (poly[k], poly[(k + 1) % poly.len()]);
        let (sp, sq) = (side(p), side(q));
        if sp >= 0.0 {
            out.push(p);
        }
        if (sp >= 0.0) != (sq >= 0.0) {
            let t = sp / (sp - sq);
            out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
        }
    }
    out
}

/// The sun a car's shadow is cast by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowSun {
    /// Toward the sun (unit, world).
    pub toward: [f32; 3],
    /// How dark the sun shadow is (0 none): the road there keeps 1 minus this.
    pub darkness: f32,
}

impl ShadowSun {
    /// The sun shadow of a car lit by `light`: by day and at dusk the course's sun (the one that lights the car),
    /// its darkness what the sky light's shade takes away (1 minus [`crate::SkyLight::floor`]) times the car's
    /// sun-shade factor F ([`RaceCarLight::sun_shade`]). None at night, on a course with no sun, or when nothing
    /// would show.
    pub fn of(light: &RaceCarLight) -> Option<ShadowSun> {
        let sky = &light.sky;
        if sky.open.is_none() || sky.sun.source == SunSource::None {
            return None;
        }
        ShadowSun::new(sky.sun.toward, (1.0 - sky.floor) * light.sun_shade)
    }

    /// A sun toward `toward` of darkness `darkness` (clamped to 0..1); None when it would not show or the direction
    /// is not one.
    pub fn new(toward: [f32; 3], darkness: f32) -> Option<ShadowSun> {
        let t = normalized(toward)?;
        let darkness = if darkness.is_finite() {
            darkness.clamp(0.0, 1.0)
        } else {
            0.0
        };
        (darkness > 0.005 && t[1] > 0.0).then_some(ShadowSun { toward: t, darkness })
    }
}

/// Where one car is this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowPose {
    /// The car's frame to the world (the frame its [`Footprint`] is in).
    pub body: Mat4,
    /// Each tire's contact with the road (world), in GT2's wheel order.
    pub contacts: [[f32; 3]; 4],
}

impl ShadowPose {
    /// The car's up axis (world, unit; y when the frame has none).
    pub fn up(&self) -> [f32; 3] {
        normalized([self.body[1][0], self.body[1][1], self.body[1][2]]).unwrap_or([0.0, 1.0, 0.0])
    }

    /// The road's plane under the car: a point on it (the contacts' center lifted over every contact plus
    /// [`SHADOW_LIFT_M`]) and its normal (from the diagonals, on the car's up side). None when the contacts do not
    /// span a plane.
    pub fn plane(&self) -> Option<([f32; 3], [f32; 3])> {
        let w = &self.contacts;
        let d1 = sub(w[3], w[0]);
        let d2 = sub(w[2], w[1]);
        let mut n = normalized(cross(d1, d2))?;
        if dot(n, self.up()) < 0.0 {
            n = n.map(|v| -v);
        }
        let c = centre(w);
        let h = w.iter().map(|p| dot(sub(*p, c), n)).fold(0.0f32, f32::max);
        Some((add(c, scale(n, h + SHADOW_LIFT_M)), n))
    }
}

/// One car's contact shadow: its image's material and its four wedges, each a mesh with the footprint's points it
/// is placed by (center, first tire, second tire).
#[derive(Clone, Debug)]
pub struct CarShadow {
    pub footprint: Footprint,
    wedges: Vec<(MeshId, [usize; 2])>,
}

impl CarShadow {
    /// Makes the contact shadow of `footprint` on `r` (its image, a material, four meshes).
    pub fn new(r: &mut dyn Renderer, footprint: Footprint) -> Result<CarShadow, RenderError> {
        let [x0, z0, x1, z1] = footprint.rect();
        let tex = r.create_texture(&footprint.image(64, 128), true)?;
        let mat = r.create_material(&shadow_material(Some(tex)))?;
        let mut wedges = Vec::with_capacity(4);
        for (pair, poly) in footprint.wedges() {
            if poly.len() < 3 {
                continue;
            }
            let vertices: Vec<Vertex> = poly
                .iter()
                .map(|p| vertex([p[0], 0.0, p[1]], [(p[0] - x0) / (x1 - x0), (p[1] - z0) / (z1 - z0)]))
                .collect();
            let indices: Vec<u32> = (1..poly.len() as u32 - 1).flat_map(|k| [0, k, k + 1]).collect();
            let count = indices.len() as u32;
            let mesh = r.create_mesh(&MeshData {
                vertices,
                indices,
                ranges: vec![Range {
                    first: 0,
                    count,
                    material: mat,
                }],
            })?;
            wedges.push((mesh, pair));
        }
        Ok(CarShadow { footprint, wedges })
    }

    /// The contact shadow's draws for a car at `pose` in a frame of exposure `exposure`.
    pub fn contact(&self, pose: &ShadowPose, exposure: f32) -> Vec<DrawItem> {
        let c = self.footprint.centre();
        let cw = centre(&pose.contacts);
        let up = pose.up();
        self.wedges
            .iter()
            .filter_map(|&(mesh, [i, j])| {
                let m = wedge_transform(
                    [c, self.footprint.wheels[i], self.footprint.wheels[j]],
                    [cw, pose.contacts[i], pose.contacts[j]],
                    up,
                )?;
                Some(shadow_item(mesh, m, None, exposure))
            })
            .collect()
    }
}

/// The affine map that takes footprint points `local` (x, z; y = 0) to `world` (center, tire, tire), the footprint's
/// y along `up`, lifted [`SHADOW_LIFT_M`] along it. None when either triangle has no area.
pub fn wedge_transform(local: [[f32; 2]; 3], world: [[f32; 3]; 3], up: [f32; 3]) -> Option<Mat4> {
    let (e1, e2) = (sub2(local[1], local[0]), sub2(local[2], local[0]));
    let det = cross2(e1, e2);
    if det.abs() < 1e-6 {
        return None;
    }
    let (w1, w2) = (sub(world[1], world[0]), sub(world[2], world[0]));
    if dot(cross(w1, w2), cross(w1, w2)) < 1e-12 {
        return None;
    }
    // [Lx Lz] [e1 e2] = [w1 w2]
    let lx: [f32; 3] = core::array::from_fn(|a| (w1[a] * e2[1] - w2[a] * e1[1]) / det);
    let lz: [f32; 3] = core::array::from_fn(|a| (w2[a] * e1[0] - w1[a] * e2[0]) / det);
    let o = add(world[0], scale(up, SHADOW_LIFT_M));
    let t: [f32; 3] = core::array::from_fn(|a| o[a] - lx[a] * local[0][0] - lz[a] * local[0][1]);
    Some([
        [lx[0], lx[1], lx[2], 0.0],
        [up[0], up[1], up[2], 0.0],
        [lz[0], lz[1], lz[2], 0.0],
        [t[0], t[1], t[2], 1.0],
    ])
}

/// The sun shadow's frame on a plane: its origin and normal, its z along the sun's light over the plane. Returns
/// (frame to world, the light's direction in the frame), None when the sun is too low over the plane.
pub fn sun_frame(origin: [f32; 3], normal: [f32; 3], sun: &ShadowSun, along: [f32; 3]) -> Option<(Mat4, [f32; 3])> {
    let y = normalized(normal)?;
    if dot(sun.toward, y) < SUN_MIN_UP {
        return None;
    }
    let d = sun.toward.map(|v| -v);
    let z = normalized(sub(d, scale(y, dot(d, y))))
        .or_else(|| normalized(sub(along, scale(y, dot(along, y)))))
        .or_else(|| normalized(cross([1.0, 0.0, 0.0], y)))?;
    let x = cross(y, z);
    let m = [
        [x[0], x[1], x[2], 0.0],
        [y[0], y[1], y[2], 0.0],
        [z[0], z[1], z[2], 0.0],
        [origin[0], origin[1], origin[2], 1.0],
    ];
    Some((m, [dot(d, x), dot(d, y), dot(d, z)]))
}

/// The inverse of a rigid frame (orthonormal axes and a place).
pub fn rigid_inverse(m: &Mat4) -> Mat4 {
    let ax = |c: usize| [m[c][0], m[c][1], m[c][2]];
    let t = [m[3][0], m[3][1], m[3][2]];
    let (x, y, z) = (ax(0), ax(1), ax(2));
    [
        [x[0], y[0], z[0], 0.0],
        [x[1], y[1], z[1], 0.0],
        [x[2], y[2], z[2], 0.0],
        [-dot(x, t), -dot(y, t), -dot(z, t), 1.0],
    ]
}

/// Flattens a point onto the plane y = 0 along `d` (the light's direction, `d.y` < 0): `p - (p.y / d.y) d`.
pub fn flatten_along(d: [f32; 3]) -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [-d[0] / d[1], 0.0, -d[2] / d[1], 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// The camera that sees the plane y = 0's rectangle `[x0, z0, x1, z1]` from straight above, filling a square
/// target: x to the right, z down the picture (so texture u runs along x from x0, v along z from z0).
pub fn mask_camera(rect: [f32; 4]) -> Camera {
    let (cx, cz) = ((rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0);
    let (hx, hz) = (
        ((rect[2] - rect[0]) / 2.0).max(1e-3),
        ((rect[3] - rect[1]) / 2.0).max(1e-3),
    );
    Camera {
        eye: [cx, MASK_EYE_M, cz],
        target: [cx, 0.0, cz],
        up: [0.0, 0.0, -1.0],
        fov_y: 2.0 * (hz / MASK_EYE_M).atan(),
        near: 1.0,
        center: [0.0, 0.0],
        x_scale: hz / hx,
    }
}

/// The renderer's side of the sun shadows of one race picture: the mask every car is drawn into, then blurred into
/// its own target (one per car slot, read by the quad on the road while the picture draws).
#[derive(Debug)]
pub struct ShadowTargets {
    mask: TargetId,
    mask_mat: MaterialId,
    blur_quad: MeshId,
    /// The unit square's triangles (the grid on the road): each one's corners and its mesh.
    grid: Vec<([[f32; 2]; 3], MeshId)>,
    slots: Vec<(TargetId, MaterialId)>,
    /// An earlier race's targets (all of one size), used before new ones are made.
    spare: Vec<TargetId>,
}

/// One car's sun shadow this frame.
#[derive(Clone, Debug)]
pub struct SunDraw {
    /// The draws on the road (the grid's triangles).
    pub items: Vec<DrawItem>,
    /// The shadow's box on the plane, meters (across, along the sun).
    pub size: [f32; 2],
    /// How many of the grid's points lie on the road (the rest on the plane).
    pub on_road: usize,
    /// The grid's points under (the first) and over (the second) the plane, most, meters.
    pub off_plane: [f32; 2],
}

impl ShadowTargets {
    /// The mask target, its materials and the quads on `r`. `spare`: an earlier race's targets
    /// ([`ShadowTargets::into_targets`]), used first.
    pub fn new(r: &mut dyn Renderer, mut spare: Vec<TargetId>) -> Result<ShadowTargets, RenderError> {
        let mask = match spare.pop() {
            Some(t) => t,
            None => r.create_target(MASK_SIZE, MASK_SIZE)?,
        };
        let mask_tex = r.target_texture(mask)?;
        let mask_mat = r.create_material(&MaterialDesc {
            vertex_color: VertexColorMode::Ignore,
            lit: false,
            filter: Filter::Nearest,
            ..MaterialDesc::default()
        })?;
        let blur_mat = r.create_material(&MaterialDesc {
            texture: Some(mask_tex),
            filter: Filter::Linear,
            wrap: [Wrap::Clamp; 2],
            alpha: AlphaMode::Blend {
                mode: BlendMode::Add,
                stp: false,
            },
            vertex_color: VertexColorMode::Ignore,
            lit: false,
            ..MaterialDesc::default()
        })?;
        let blur_quad = r.create_mesh(&quad(-BLUR_PAD, 1.0 + BLUR_PAD, blur_mat))?;
        let grid = grid_triangles(SUN_GRID)
            .into_iter()
            .map(|t| Ok((t, r.create_mesh(&triangle(t, blur_mat))?)))
            .collect::<Result<Vec<_>, RenderError>>()?;
        Ok(ShadowTargets {
            mask,
            mask_mat,
            blur_quad,
            grid,
            slots: Vec::new(),
            spare,
        })
    }

    /// Its targets, for the next race's.
    pub fn into_targets(self) -> Vec<TargetId> {
        let mut t = self.spare;
        t.push(self.mask);
        t.extend(self.slots.iter().map(|s| s.0));
        t
    }

    /// The sun shadow's draws for car slot `slot` at `pose`, casting `items` (the car's draws this frame) along `sun`
    /// in a frame of exposure `exposure`: draws the mask and its blur now (into the slot's target), returns the grid
    /// on the road. `road` gives the road's height under a point (the highest road no more than a meter over it;
    /// None: no road there), so the shadow lies on the road past the plane under the car (a crest, a dip, a kerb);
    /// without it the grid lies on the plane. None when the sun is too low over the road's plane.
    #[allow(clippy::too_many_arguments)]
    pub fn sun(
        &mut self,
        r: &mut dyn Renderer,
        slot: usize,
        pose: &ShadowPose,
        footprint: &Footprint,
        sun: &ShadowSun,
        items: &[DrawItem],
        exposure: f32,
        road: Option<&dyn Fn([f32; 3]) -> Option<f32>>,
    ) -> Result<Option<SunDraw>, RenderError> {
        let Some((origin, normal)) = pose.plane() else {
            return Ok(None);
        };
        let along = [pose.body[2][0], pose.body[2][1], pose.body[2][2]];
        let Some((frame, d)) = sun_frame(origin, normal, sun, along) else {
            return Ok(None);
        };
        let to_plane = mat4_mul(&flatten_along(d), &rigid_inverse(&frame));
        // the shadow's box: the car's box corners cast onto the plane, and the blur's reach
        let mut rect = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for k in 0..8 {
            let p = [
                if k & 1 == 0 { footprint.min[0] } else { footprint.max[0] },
                if k & 2 == 0 { footprint.min[1] } else { footprint.max[1] },
                if k & 4 == 0 { footprint.min[2] } else { footprint.max[2] },
            ];
            let q = mat4_transform_point(&to_plane, mat4_transform_point(&pose.body, p));
            rect = [
                rect[0].min(q[0]),
                rect[1].min(q[2]),
                rect[2].max(q[0]),
                rect[3].max(q[2]),
            ];
        }
        let m = 2.0 * SUN_BLUR_M + 0.1;
        let rect = [rect[0] - m, rect[1] - m, rect[2] + m, rect[3] + m];
        if !rect.iter().all(|v| v.is_finite()) || rect[2] - rect[0] > 40.0 || rect[3] - rect[1] > 40.0 {
            return Ok(None);
        }
        let camera = mask_camera(rect);
        // the mask: white (lit), the car flattened onto the plane in black (its cover, not its darkness: see
        // `blur_levels`)
        let cast: Vec<DrawItem> = items
            .iter()
            .filter(|it| it.layer == Layer::Scene && it.door != 0.0)
            .map(|it| DrawItem {
                transform: mat4_mul(&to_plane, &it.transform),
                tint: [0.0, 0.0, 0.0, 1.0],
                material: Some(self.mask_mat),
                light_row: None,
                lamp: 0.0,
                highlight: false,
                ..*it
            })
            .collect();
        r.render(self.mask, &flat_frame(camera, [1.0; 4], &cast))?;
        // the blur: the shadow's factor as the clear, eight shifted copies of the mask added over it
        let (floor, tap) = blur_levels(sun.darkness);
        let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
        let taps: Vec<DrawItem> = BLUR_TAPS
            .iter()
            .map(|&(a, f)| {
                let (s, c) = (a.to_radians()).sin_cos();
                let (ox, oz) = (c * f * SUN_BLUR_M, s * f * SUN_BLUR_M);
                DrawItem {
                    tint: [tap, tap, tap, 1.0],
                    ..DrawItem::new(self.blur_quad, rect_map(rect[0] + ox, rect[1] + oz, w, h))
                }
            })
            .collect();
        let (target, mat) = self.slot(r, slot)?;
        r.render(target, &flat_frame(camera, [floor, floor, floor, 1.0], &taps))?;
        // the grid: each point of the unit square on the plane, moved along the sun's light onto the road. The road
        // is the course's road data (the physics road), whose height is the drawn road's give or take a few
        // centimeters, and the car's wheels sit on neither exactly (a GT2 car on a GT4 course: up to 6 cm over or
        // under it on Assisi): the grid takes the road's shape anchored at the wheels, the road's height less its
        // mean height over the contacts, so under the car it is where the plane is and past it follows the road.
        // Only a road below the wheels moves the grid (GT4SHADOW): where the road data sits above them (GT4 contacts
        // run up to 14 cm off it while driving) lowering the grid by that much put it under the drawn road, where the
        // depth test removed the whole shadow, so there the grid lies on the road data as it is
        let road = road.and_then(|f| {
            let over: Vec<f32> = pose.contacts.iter().filter_map(|c| Some(f(*c)? - c[1])).collect();
            (!over.is_empty()).then(|| (f, anchor_offset(&over)))
        });
        let anchored = road.map(|(f, off)| move |p: [f32; 3]| f([p[0], p[1] + off, p[2]]).map(|h| h - off));
        let road = anchored.as_ref().map(|f| f as &dyn Fn([f32; 3]) -> Option<f32>);
        let place = mat4_mul(&frame, &rect_map(rect[0], rect[1], w, h));
        let n = [frame[1][0], frame[1][1], frame[1][2]];
        let place_origin = [frame[3][0], frame[3][1], frame[3][2]];
        let light = sun.toward.map(|v| -v);
        let mut on_road = 0;
        let points: Vec<[f32; 3]> = (0..(SUN_GRID + 1) * (SUN_GRID + 1))
            .map(|k| {
                let (i, j) = (k % (SUN_GRID + 1), k / (SUN_GRID + 1));
                let uv = [i as f32 / SUN_GRID as f32, j as f32 / SUN_GRID as f32];
                // on the plane (which holds the lift): down by the lift, the triangles' placing adds it back
                let p = sub(
                    mat4_transform_point(&place, [uv[0], 0.0, uv[1]]),
                    scale(n, SHADOW_LIFT_M),
                );
                match road.and_then(|f| on_the_road(p, light, f)) {
                    Some(q) => {
                        on_road += 1;
                        q
                    }
                    None => p,
                }
            })
            .collect();
        let off: Vec<f32> = points
            .iter()
            .map(|q| dot(sub(*q, place_origin), n) + SHADOW_LIFT_M)
            .collect();
        let off_plane = [
            off.iter().copied().fold(0.0f32, f32::min),
            off.iter().copied().fold(0.0f32, f32::max),
        ];
        let at = |c: [f32; 2]| {
            let (i, j) = (
                (c[0] * SUN_GRID as f32).round() as usize,
                (c[1] * SUN_GRID as f32).round() as usize,
            );
            points[j * (SUN_GRID + 1) + i]
        };
        let items = self
            .grid
            .iter()
            .filter_map(|&(t, mesh)| {
                let m = wedge_transform(t, t.map(at), n)?;
                Some(shadow_item(mesh, m, Some(mat), exposure))
            })
            .collect();
        Ok(Some(SunDraw {
            items,
            size: [w, h],
            on_road,
            off_plane,
        }))
    }

    /// Slot `k`'s target and its ground material (made on first use).
    fn slot(&mut self, r: &mut dyn Renderer, k: usize) -> Result<(TargetId, MaterialId), RenderError> {
        while self.slots.len() <= k {
            let t = match self.spare.pop() {
                Some(t) => t,
                None => r.create_target(MASK_SIZE, MASK_SIZE)?,
            };
            let tex = r.target_texture(t)?;
            let m = r.create_material(&shadow_material(Some(tex)))?;
            self.slots.push((t, m));
        }
        Ok(self.slots[k])
    }
}

/// The sun shadow's blur for darkness `darkness`: (the slot target's clear, each tap's tint). The clear is the
/// shadow's factor (1 - darkness) and each of the eight taps adds the mask (1 lit, 0 under the car) times a little
/// over an eighth of the darkness, so the lit road sums past 1 (the target clamps it to 1) and the shadow's middle
/// is the clear alone. Why (SHADOWSLOPE): the target holds 8 bits, and each tap is rounded to
/// a 255th as it is added; when the taps carried the factor (the mask in the factor, each tap an eighth) the eight
/// equal roundings moved the middle in steps of 8 / 255 (about 3 %), so a darkness easing under GT3 / GT4 road
/// shade jumped every few ticks. Now the middle moves by a 255th.
pub fn blur_levels(darkness: f32) -> (f32, f32) {
    let d = if darkness.is_finite() {
        darkness.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (1.0 - d, d / BLUR_TAPS.len() as f32 + 1.0 / 255.0)
}

/// Where the sun's light through `p` (a point on the plane under the car) meets the road: `light` the light's
/// direction (unit, downward), `road` the road's height under a point. None when there is no road there or it is
/// more than [`SUN_ROAD_REACH_M`] from the plane (the point then stays on the plane).
pub fn on_the_road(p: [f32; 3], light: [f32; 3], road: &dyn Fn([f32; 3]) -> Option<f32>) -> Option<[f32; 3]> {
    if light[1] > -1e-3 {
        return None;
    }
    // along the light by the road's height under the last point (three steps: the road under a car's shadow is
    // close to a plane, so this settles in one or two)
    let mut t = 0.0f32;
    for _ in 0..3 {
        let q = add(p, scale(light, t));
        let h = road([q[0], q[1].max(p[1]), q[2]])?;
        t = (h - p[1]) / light[1];
    }
    // (at a kerb's face the steps need not settle: the point goes on the road where the last step left it)
    let q = add(p, scale(light, t));
    let h = road([q[0], q[1].max(p[1]), q[2]])?;
    let dv = h - p[1];
    if dv.abs() > SUN_ROAD_REACH_M {
        return None;
    }
    // over the plane: on the road; under it: by the slack less
    let dv = if dv >= 0.0 {
        dv
    } else {
        (dv + SUN_ROAD_SLACK_M).min(0.0)
    };
    Some(add(p, scale(light, dv / light[1])))
}

/// The unit square's triangles for an `n` by `n` grid (x, z), each counterclockwise seen from above as the quad's.
fn grid_triangles(n: usize) -> Vec<[[f32; 2]; 3]> {
    let f = |i: usize| i as f32 / n as f32;
    (0..n * n)
        .flat_map(|k| {
            let (i, j) = (k % n, k / n);
            let (a, b, c, d) = ([f(i), f(j)], [f(i + 1), f(j)], [f(i + 1), f(j + 1)], [f(i), f(j + 1)]);
            [[a, b, c], [a, c, d]]
        })
        .collect()
}

/// One triangle of the plane y = 0 (x, z; texture coordinates the same).
fn triangle(t: [[f32; 2]; 3], material: MaterialId) -> MeshData {
    MeshData {
        vertices: t.iter().map(|q| vertex([q[0], 0.0, q[1]], *q)).collect(),
        indices: vec![0, 1, 2],
        ranges: vec![Range {
            first: 0,
            count: 3,
            material,
        }],
    }
}

/// The blur's taps: (angle in degrees, share of [`SUN_BLUR_M`]).
const BLUR_TAPS: [(f32, f32); 8] = [
    (0.0, 1.0),
    (90.0, 1.0),
    (180.0, 1.0),
    (270.0, 1.0),
    (45.0, 0.5),
    (135.0, 0.5),
    (225.0, 0.5),
    (315.0, 0.5),
];

/// A shadow's material: its image (clamped, smooth), multiplied into the picture, over the road by
/// [`SHADOW_LAYER`], no depth writes.
fn shadow_material(texture: Option<engine_render::TextureId>) -> MaterialDesc {
    MaterialDesc {
        texture,
        filter: Filter::Linear,
        wrap: [Wrap::Clamp; 2],
        alpha: AlphaMode::Blend {
            mode: BlendMode::Multiply,
            stp: false,
        },
        vertex_color: VertexColorMode::Ignore,
        cull: Cull::None,
        depth_write: Some(false),
        lit: false,
        layer: SHADOW_LAYER,
        ..MaterialDesc::default()
    }
}

/// A shadow's draw: its tint undoes the frame's exposure, so the image's factor is what multiplies the picture.
fn shadow_item(mesh: MeshId, transform: Mat4, material: Option<MaterialId>, exposure: f32) -> DrawItem {
    let k = if exposure.is_finite() && exposure > 0.0 {
        1.0 / exposure
    } else {
        1.0
    };
    DrawItem {
        tint: [k, k, k, 1.0],
        material,
        ..DrawItem::new(mesh, transform)
    }
}

/// The unit square of the plane y = 0 (x, z from `lo` to `hi`, texture coordinates the same).
fn quad(lo: f32, hi: f32, material: MaterialId) -> MeshData {
    let p = [[lo, lo], [hi, lo], [hi, hi], [lo, hi]];
    MeshData {
        vertices: p.iter().map(|q| vertex([q[0], 0.0, q[1]], *q)).collect(),
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![Range {
            first: 0,
            count: 6,
            material,
        }],
    }
}

/// The unit square to the rectangle from (x0, z0), `w` by `h`, on the plane y = 0.
fn rect_map(x0: f32, z0: f32, w: f32, h: f32) -> Mat4 {
    [
        [w, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, h, 0.0],
        [x0, 0.0, z0, 1.0],
    ]
}

fn flat_frame<'a>(camera: Camera, clear: [f32; 4], items: &'a [DrawItem]) -> Frame<'a> {
    Frame {
        camera,
        light: Light::default(),
        exposure: 1.0,
        clear,
        items,
        env: None,
    }
}

fn vertex(position: [f32; 3], uv: [f32; 2]) -> Vertex {
    Vertex {
        position,
        normal: [0.0, 1.0, 0.0],
        uv,
        color: [255; 4],
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    a.map(|v| v * k)
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalized(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(a, a).sqrt();
    (l.is_normal() && l.is_finite()).then(|| a.map(|v| v / l))
}

fn centre(w: &[[f32; 3]; 4]) -> [f32; 3] {
    core::array::from_fn(|a| w.iter().map(|p| p[a]).sum::<f32>() / 4.0)
}

/// The sun grid's anchor: the road data's mean height over the wheels' contacts, used only when the road is below them
/// (GT4SHADOW). A road above them leaves the grid on the road data, so it never sinks under the drawn road.
fn anchor_offset(over: &[f32]) -> f32 {
    if over.is_empty() {
        return 0.0;
    }
    (over.iter().sum::<f32>() / over.len() as f32).min(0.0)
}

#[cfg(test)]
mod tests;
