//! A view's shot as the drawing takes it: the race camera's shot
//! ([`race_state::Shot`]) with how it was chosen ([`CameraMode`]: a change is a cut) and its rear-view mirror's shot,
//! blended between two ticks for a display frame ([`CameraShot::blend`]). Also the views made from a shot and the
//! watched car as it is drawn: the hood view ([`CameraShot::hood`]), the mirror's view ([`CameraShot::mirror_view`])
//! and the fixed car-look cameras for measuring ([`CarLook`]); and the camera log's words ([`CameraShot::log_words`]).
//!
//! Turning a shot into the renderer's camera is the drawing's: the renderer's types stay out of this crate.

use race_state::Shot;

use crate::math::{self, M3, V3};

/// How a view's shot was chosen (a change is a cut).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraMode {
    /// The shot's kind and its index ([`race_state::ShotKind`] as numbers).
    pub kind: u8,
    pub index: u8,
    /// The player's view (chase near, chase far, in the car) as a number.
    pub player_view: u8,
    /// The car watched.
    pub target: u8,
    pub look_back: bool,
    /// The hood view: the eye is in the car, looking forward (the in-car view, or the start fly-by's zoom into it);
    /// the drawing moves the eye to the front of the watched car's body ([`CameraShot::hood`]).
    pub hood: bool,
}

/// A view's camera for the drawing: the eye (meters, course space), the axes (columns: right, up, back), the lens
/// (the shift: where the screen's center looks off the axis, as tangents, `right * shift.0 - up * shift.1 - back`;
/// the vertical field of view, radians; the horizontal scale against square pixels of a 4:3 picture) and its LOD
/// zoom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraShot {
    pub eye: [f64; 3],
    pub axes: [[f64; 3]; 3],
    pub shift: (f64, f64),
    pub fov_y: f64,
    /// GT2's race lens: 1.1 (its 320 x 264 window in 320 x 240 pixels).
    pub x_scale: f64,
    /// The tangent of half the lens's wider field, for the car draw's level and wheel rules.
    pub lod_zoom: f64,
    pub mode: CameraMode,
    /// The rear-view mirror's shot, when the view has one (drawn in the hood view: [`CameraShot::mirror_view`]).
    /// Not part of the mode: it never cuts the blend.
    pub mirror: Option<Shot>,
}

impl CameraShot {
    /// The race camera's shot `s` with its mode and its mirror's shot.
    pub fn of(s: &Shot, mode: CameraMode, mirror: Option<Shot>) -> CameraShot {
        CameraShot {
            eye: s.eye,
            axes: s.axes,
            shift: (s.shift[0], s.shift[1]),
            fov_y: s.fov_y,
            x_scale: s.x_scale,
            lod_zoom: s.lod_zoom,
            mode,
            mirror,
        }
    }

    /// From `a` to `b` by `t` (0..1): the eye and the lens lerped, the axes slerped; the mode is `b`'s, and the
    /// mirror blended when both have one.
    pub fn blend(a: &CameraShot, b: &CameraShot, t: f64) -> CameraShot {
        if t >= 1.0 {
            return *b;
        }
        if t <= 0.0 {
            return *a;
        }
        CameraShot {
            eye: math::lerp3(a.eye, b.eye, t),
            axes: math::slerp_columns(&a.axes, &b.axes, t),
            shift: (math::lerp(a.shift.0, b.shift.0, t), math::lerp(a.shift.1, b.shift.1, t)),
            fov_y: math::lerp(a.fov_y, b.fov_y, t),
            x_scale: math::lerp(a.x_scale, b.x_scale, t),
            lod_zoom: math::lerp(a.lod_zoom, b.lod_zoom, t),
            mode: b.mode,
            mirror: match (a.mirror, b.mirror) {
                (Some(p), Some(q)) => Some(blend_shot(&p, &q, t)),
                (_, m) => m,
            },
        }
    }

    /// The mirror's view (None: the view has no mirror). Its axes are mirrored (the back column turned round), so
    /// drawn as a camera, looking along minus the back column, it shows the view behind unmirrored; the drawing flips
    /// the picture left-right when it places it. The mirror is drawn into a window of its lens's own shape, so its
    /// pixels are square.
    pub fn mirror_view(&self) -> Option<CameraShot> {
        let m = self.mirror?;
        Some(CameraShot {
            x_scale: 1.0,
            mirror: None,
            ..CameraShot::of(&m, self.mode, None)
        })
    }

    /// The hood view of the watched car, drawn at `position` turned by `rotation` (its columns the car's axes, a
    /// scale per axis allowed), on `mount`: the eye at [`HoodMount::eye`] for this shot's lens, the axes the car's
    /// own (normalized), so the view follows the car's heading, pitch and roll rigidly (no lag, as GT2's in-car view).
    /// The lens, the LOD zoom, the mode and the mirror are kept.
    pub fn hood(&self, position: V3, rotation: &M3, mount: &HoodMount) -> CameraShot {
        let m = rotation;
        let local = mount.eye(self.fov_y, self.shift.1);
        let eye = math::add(position, math::apply(m, local));
        let unit = |j: usize| {
            let c = [m[0][j], m[1][j], m[2][j]];
            let n = math::length(c);
            if n > 1e-9 { c.map(|v| v / n) } else { [0.0; 3] }
        };
        let (x, y, z) = (unit(0), unit(1), unit(2));
        CameraShot {
            eye,
            // columns: right, up, back (the car's x, y, z: its front is -z)
            axes: core::array::from_fn(|i| [x[i], y[i], z[i]]),
            ..*self
        }
    }

    /// The camera log's words for this shot and the watched car's place `car`: the eye, the back axis, the car in
    /// the camera's frame (right, up, back), the field of view, the x scale and the shift.
    pub fn log_words(&self, car: V3) -> String {
        let col = |j: usize| [self.axes[0][j], self.axes[1][j], self.axes[2][j]];
        let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (r, u, b) = (col(0), col(1), col(2));
        let d = math::sub(car, self.eye);
        format!(
            "{:.5} {:.5} {:.5} {:.6} {:.6} {:.6} {:.5} {:.5} {:.5} {:.6} {:.5} {:.6} {:.6}",
            self.eye[0],
            self.eye[1],
            self.eye[2],
            b[0],
            b[1],
            b[2],
            dot(d, r),
            dot(d, u),
            dot(d, b),
            self.fov_y,
            self.x_scale,
            self.shift.0,
            self.shift.1
        )
    }
}

/// `a` to `b` by `t`: the pose and the lens; the kind, the car and the cut are `b`'s.
fn blend_shot(a: &Shot, b: &Shot, t: f64) -> Shot {
    Shot {
        eye: math::lerp3(a.eye, b.eye, t),
        axes: math::slerp_columns(&a.axes, &b.axes, t),
        fov_y: math::lerp(a.fov_y, b.fov_y, t),
        shift: [
            math::lerp(a.shift[0], b.shift[0], t),
            math::lerp(a.shift[1], b.shift[1], t),
        ],
        x_scale: math::lerp(a.x_scale, b.x_scale, t),
        lod_zoom: math::lerp(a.lod_zoom, b.lod_zoom, t),
        ..*b
    }
}

/// Where the hood view's eye goes on a car: the box of its body as drawn, in the car's frame (meters, x right, y up,
/// the front toward -z). Every title's car the same way, nothing per car.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoodMount {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

/// The hood view's rules: the eye this far above the body box's top, meters
/// ...
pub const HOOD_ABOVE_M: f64 = 0.05;
/// ... the nose's top edge estimated at this share of the box's height over its bottom ...
pub const HOOD_NOSE_SHARE: f64 = 0.35;
/// ... and placed this share of the picture's height over its bottom edge; the eye's distance behind the box's front
/// follows from the lens, kept between these shares of the box's length.
pub const HOOD_NOSE_SCREEN: f64 = 0.15;
pub const HOOD_BACK_MIN: f64 = 0.15;
pub const HOOD_BACK_MAX: f64 = 0.5;

impl HoodMount {
    /// From a body box (None: no body part had bounds, or the box is flat).
    pub fn new(lo: [f64; 3], hi: [f64; 3]) -> Option<HoodMount> {
        let ok = (0..3).all(|a| lo[a].is_finite() && hi[a].is_finite() && hi[a] - lo[a] > 0.05);
        ok.then_some(HoodMount { lo, hi })
    }

    /// The eye in the car's frame for a lens of vertical field `fov_y` (radians) whose screen center looks `shift_y`
    /// (a tangent, down positive, [`CameraShot::shift`]) off its axis, the camera looking along the car's -z.
    pub fn eye(&self, fov_y: f64, shift_y: f64) -> [f64; 3] {
        let (lo, hi) = (self.lo, self.hi);
        let (length, height) = (hi[2] - lo[2], hi[1] - lo[1]);
        let y = hi[1] + HOOD_ABOVE_M;
        let nose = lo[1] + HOOD_NOSE_SHARE * height;
        // the picture's vertical tangent at HOOD_NOSE_SCREEN over the bottom edge (up positive)
        let t = (fov_y * 0.5).tan();
        let tan_nose = -shift_y - t + 2.0 * t * HOOD_NOSE_SCREEN;
        let back = if tan_nose < -1e-3 {
            (y - nose) / -tan_nose
        } else {
            HOOD_BACK_MIN * length
        };
        let back = back.clamp(HOOD_BACK_MIN * length, HOOD_BACK_MAX * length);
        [(lo[0] + hi[0]) * 0.5, y, lo[2] + back]
    }
}

/// A fixed camera on a car in the car's own frame (for measuring: every title's cars seen the same way): the eye
/// and the point it looks at (meters, x right, y up, the front toward -z) and the vertical field of view, degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarLook {
    pub eye: V3,
    pub look: V3,
    pub fov_deg: f64,
}

impl CarLook {
    /// By name: `side` (from the right, at wheel height), `front3q`, `rear3q`, `low` (from the right, at road height,
    /// close: the tires against the road), `high` (7 m up, 9 m behind, looking 30 m ahead: the field over the car).
    pub fn named(name: &str) -> Option<CarLook> {
        let (eye, look, fov_deg) = match name {
            "side" => ([5.5, 0.6, 0.0], [0.0, 0.5, 0.0], 40.0),
            "front3q" => ([4.0, 1.4, -5.0], [0.0, 0.5, 0.0], 40.0),
            "rear3q" => ([4.0, 1.4, 5.0], [0.0, 0.5, 0.0], 40.0),
            "low" => ([3.2, 0.05, -1.2], [0.0, 0.15, -1.2], 40.0),
            "high" => ([0.0, 7.0, 9.0], [0.0, 0.0, -30.0], 50.0),
            _ => return None,
        };
        Some(CarLook { eye, look, fov_deg })
    }

    /// The eye, the point looked at and the up direction in course space for a car drawn at `position` turned by
    /// `rotation` (its columns the car's axes).
    pub fn place(&self, position: V3, rotation: &M3) -> (V3, V3, V3) {
        let at = |q: V3| math::add(position, math::apply(rotation, q));
        let up = [rotation[0][1], rotation[1][1], rotation[2][1]];
        (at(self.eye), at(self.look), up)
    }
}

#[cfg(test)]
mod tests;
