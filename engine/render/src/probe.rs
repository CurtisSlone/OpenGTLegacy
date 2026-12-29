//! The shared coat: one clear-coat Fresnel sheen added to every coated item the same way, whatever made it.
//!
//! What a coated surface reflects comes from two cube maps, each kept as a strip of six square faces (face `f` at
//! `x = f x size`; [`FACES`] gives each face's forward and up axes, [`face_of`] and [`dir_of`] map a direction to a
//! face's texel place and back):
//!
//! * the **sky probe** ([`SkyProbe`]): a painted sky with its sun, built once at load by the caller; and
//! * the **live cube** ([`LiveCube`]): the scene around a point, drawn by the renderer itself (the coated items
//!   left out), [`LiveCube::faces`] faces a picture in turn (all six after a cut), read with parallax.
//!
//! Per pixel ([`coat_add`], `mesh.wgsl` `coat`): `R` the view reflected about the normal, `cos = N . V`;
//! `sky = probe(R)`; `cube = mix(sky, live(R), share)` processed (its brightness less [`CUBE_FLOOR`],
//! [`CUBE_SATURATION`] of its saturation, times [`CUBE_GAIN`]); then
//! `coat = strength x mix(sky, cube, CUBE_SHARE) x w(cos)`, both shares processed, with the one weight
//! `w = mix(COAT_FACE, COAT_EDGE, (1 - cos)^5)`: little head-on, all of it at a grazing view. The coat is added in
//! shown units on a coated item's lit materials, its light mask's keep texels left out, and the sum goes through
//! the one highlight limit.

use crate::math::{cross, dot};
use crate::scene::{Camera, TextureId};

/// The coat's full strength (96 / 128).
pub const COAT_STRENGTH: f32 = 0.75;
/// The coat weight head-on and at grazing.
pub const COAT_FACE: f32 = 0.15;
pub const COAT_EDGE: f32 = 1.2;
/// The cube's share of the reflection (the sky probe keeps the rest).
pub const CUBE_SHARE: f32 = 0.65;
/// The cube's processing: the floor taken off its brightness (the hue kept), its saturation, its gain.
pub const CUBE_FLOOR: f32 = 0.3;
pub const CUBE_SATURATION: f32 = 0.5;
pub const CUBE_GAIN: f32 = 1.4;
/// The live cube's soft cone (radians) and how much of it is used ("half blur": half the soft cone, half sharp).
pub const CUBE_BLUR: f32 = 0.035;
pub const CUBE_BLUR_MIX: f32 = 0.5;
/// The live cube's defaults: face size, faces a picture, reach (m), parallax sphere (m), the
/// jump (m) after which every face is drawn again.
pub const CUBE_SIZE: u32 = 128;
pub const CUBE_FACES: u32 = 3;
pub const CUBE_FAR: f32 = 400.0;
pub const CUBE_PARALLAX: f32 = 20.0;
pub const CUBE_CUT: f32 = 12.0;
/// The live cube's readers: every coated item within this distance (m) of the probe reads
/// all of it, none past [`CUBE_READ_NONE`], smoothstep between.
pub const CUBE_READ_FULL: f32 = 15.0;
pub const CUBE_READ_NONE: f32 = 40.0;

/// Each face's forward and up axes (right = forward x up): +X, -X, +Y, -Y, +Z, -Z.
pub const FACES: [([f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
];

/// Whether face `f`'s 90 degree frustum can see a sphere at `d` (from the cube's center) of radius `r`: inside its
/// forward half space and its four side planes, each widened by `r`.
pub fn face_sees(f: usize, d: [f32; 3], r: f32) -> bool {
    let (fw, up) = FACES[f % 6];
    let right = cross(fw, up);
    let df = dot(d, fw);
    let s = std::f32::consts::FRAC_1_SQRT_2;
    df >= -r
        && [dot(d, right), -dot(d, right), dot(d, up), -dot(d, up)]
            .iter()
            .all(|&x| (df - x) * s >= -r)
}

/// The course's sky probe: a strip texture of six `size` x `size` faces ([`FACES`]), in shown units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyProbe {
    pub texture: TextureId,
    pub size: u32,
}

/// The live cube a frame asks for: drawn around `center` from the frame's own items, the coated ones (the cars)
/// left out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveCube {
    pub center: [f32; 3],
    /// Face size (px).
    pub size: u32,
    /// Faces drawn a picture, in turn (1..6).
    pub faces: u32,
    /// Items farther than this (m) from the center (their bounds' center) are left out of the faces.
    pub far: f32,
    /// The parallax sphere's radius (m; 0: none).
    pub parallax: f32,
    /// Draw every face this picture (a new scene, a cut).
    pub fresh: bool,
    /// Which of the renderer's cubes: a frame with several views has one for each (split screen), so a view's cube is
    /// not drawn over by the next one's.
    pub slot: u8,
}

impl LiveCube {
    /// The default cube at `center`.
    pub fn at(center: [f32; 3]) -> LiveCube {
        LiveCube {
            center,
            size: CUBE_SIZE,
            faces: CUBE_FACES,
            far: CUBE_FAR,
            parallax: CUBE_PARALLAX,
            fresh: false,
            slot: 0,
        }
    }
}

/// What a frame's coated items reflect ([`crate::Frame::env`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReflectionEnv {
    pub sky: Option<SkyProbe>,
    pub cube: Option<LiveCube>,
}

/// The face a direction falls on and its place there (u right, v down, 0..1).
pub fn face_of(d: [f32; 3]) -> (usize, f32, f32) {
    let a = d.map(f32::abs);
    let f = if a[0] >= a[1] && a[0] >= a[2] {
        if d[0] >= 0.0 { 0 } else { 1 }
    } else if a[1] >= a[2] {
        if d[1] >= 0.0 { 2 } else { 3 }
    } else if d[2] >= 0.0 {
        4
    } else {
        5
    };
    let (fw, up) = FACES[f];
    let s = cross(fw, up);
    let m = dot(d, fw).max(1e-9);
    (f, 0.5 * (dot(d, s) / m + 1.0), 0.5 * (1.0 - dot(d, up) / m))
}

/// The direction (not unit) through face `f`'s place (u, v).
pub fn dir_of(f: usize, u: f32, v: f32) -> [f32; 3] {
    let (fw, up) = FACES[f % 6];
    let s = cross(fw, up);
    let (x, y) = (2.0 * u - 1.0, 1.0 - 2.0 * v);
    std::array::from_fn(|k| fw[k] + x * s[k] + y * up[k])
}

/// The camera that draws face `f` from `center`: 90 degrees, square.
pub fn face_camera(f: usize, center: [f32; 3]) -> Camera {
    let (fw, up) = FACES[f % 6];
    Camera {
        eye: center,
        target: std::array::from_fn(|k| center[k] + fw[k]),
        up,
        fov_y: std::f32::consts::FRAC_PI_2,
        near: 0.1,
        center: [0.0, 0.0],
        x_scale: 1.0,
    }
}

/// How much of the live cube a car `d` meters from the probe reads.
pub fn cube_read(d: f32) -> f32 {
    let x = ((CUBE_READ_NONE - d) / (CUBE_READ_NONE - CUBE_READ_FULL)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The coat's weight: `mix(COAT_FACE, COAT_EDGE, (1 - cos)^5)`.
pub fn coat_weight(cos: f32) -> f32 {
    let g = (1.0 - cos.clamp(0.0, 1.0)).powi(5);
    COAT_FACE + (COAT_EDGE - COAT_FACE) * g
}

/// The cube's processing: the brightness less [`CUBE_FLOOR`] (the hue kept), [`CUBE_SATURATION`], times
/// [`CUBE_GAIN`], at most 1.
pub fn cube_processed(c: [f32; 3]) -> [f32; 3] {
    let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let k = (l - CUBE_FLOOR).max(0.0) / l.max(1e-4);
    std::array::from_fn(|i| ((l + (c[i] - l) * CUBE_SATURATION) * k * CUBE_GAIN).min(1.0))
}

/// The coat added (shown units) at `cos = N . V` with the sky probe's `sky` and the live cube's `live` along the
/// reflected view, read at `share` (0: the sky probe stands in for the cube), times `strength`.
pub fn coat_add(sky: [f32; 3], live: [f32; 3], share: f32, cos: f32, strength: f32) -> [f32; 3] {
    let cube = cube_processed(std::array::from_fn(|k| sky[k] + (live[k] - sky[k]) * share));
    let sky = cube_processed(sky);
    let w = coat_weight(cos);
    std::array::from_fn(|k| strength * w * (sky[k] + (cube[k] - sky[k]) * CUBE_SHARE))
}

#[cfg(test)]
mod tests;
