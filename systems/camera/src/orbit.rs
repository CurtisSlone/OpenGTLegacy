//! The cameras of the tools and the menus, outside a race: an orbit over a course or around a model, free flight,
//! the menus' car view (GT2's GT Mode turntable) and its spin, and the camera behind a course's start grid.
//!
//! They answer a [`LookAt`]: an eye, a point it looks at, an up direction and a plain lens (centered, square pixels).
//! The caller hands it to its renderer. Single precision, as the drawing takes it.

/// A plain camera: where it is, what it looks at, which way is up, the vertical field of view (radians) and the
/// near plane's distance (meters). The lens is centered and its pixels square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookAt {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub fov_y: f32,
    pub near: f32,
}

const UP: [f32; 3] = [0.0, 1.0, 0.0];

/// The pitch that looks straight down (just short of a quarter turn, so the view keeps a forward direction).
pub const TOP_PITCH: f32 = std::f32::consts::FRAC_PI_2 - 1e-4;

/// The point `distance` from `center` at `yaw` (0 at +z, turning toward +x) and `pitch` above it.
fn around(center: [f32; 3], yaw: f32, pitch: f32, distance: f32) -> [f32; 3] {
    [
        center[0] + distance * pitch.cos() * yaw.sin(),
        center[1] + distance * pitch.sin(),
        center[2] + distance * pitch.cos() * yaw.cos(),
    ]
}

/// An orbit: center, yaw, pitch (radians), distance (meters).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub center: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Orbit {
    /// Over `bounds`, looking down at `pitch` from far enough to see all of it.
    pub fn over(bounds: Option<([f32; 3], [f32; 3])>, pitch: f32) -> Orbit {
        let (lo, hi) = bounds.unwrap_or(([-100.0; 3], [100.0; 3]));
        let center = std::array::from_fn(|a| 0.5 * (lo[a] + hi[a]));
        let r = ((hi[0] - lo[0]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt().max(1.0) * 0.5;
        Orbit {
            center,
            yaw: 0.0,
            pitch,
            distance: r * 1.6,
        }
    }

    pub fn look(&self) -> LookAt {
        // straight down: up is -z (north at the top, as the maps)
        let up = if self.pitch > 1.55 { [0.0, 0.0, -1.0] } else { UP };
        LookAt {
            eye: around(self.center, self.yaw, self.pitch, self.distance),
            target: self.center,
            up,
            fov_y: 0.8,
            near: (self.distance * 0.001).clamp(0.05, 5.0),
        }
    }
}

/// A free camera: position, yaw (0 along -z, a quarter turn along +x), pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fly {
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl Fly {
    pub fn forward(&self) -> [f32; 3] {
        let c = self.pitch.cos();
        [self.yaw.sin() * c, self.pitch.sin(), -self.yaw.cos() * c]
    }

    /// Moves by (ahead, right, up) meters in the camera's frame (ahead on the ground plane).
    pub fn step(&mut self, ahead: f32, right: f32, up: f32) {
        let (s, c) = (self.yaw.sin(), self.yaw.cos());
        self.eye[0] += s * ahead + c * right;
        self.eye[2] += -c * ahead + s * right;
        self.eye[1] += up;
    }

    pub fn look(&self) -> LookAt {
        let f = self.forward();
        LookAt {
            eye: self.eye,
            target: std::array::from_fn(|k| self.eye[k] + f[k]),
            up: UP,
            fov_y: 0.9,
            near: 0.1,
        }
    }

    /// From any camera's eye and the point it looks at.
    pub fn from_look(eye: [f32; 3], target: [f32; 3]) -> Fly {
        let d: [f32; 3] = std::array::from_fn(|k| target[k] - eye[k]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
        Fly {
            eye,
            yaw: d[0].atan2(-d[2]),
            pitch: (d[1] / l).clamp(-1.0, 1.0).asin(),
        }
    }
}

/// `back` meters behind `position` and `up` high, looking along `heading` (radians: 0 along -z, a quarter turn
/// along +x) at a point 40 m on and 1 m up.
pub fn behind(position: [f32; 3], heading: f32, back: f32, up: f32) -> LookAt {
    let f = [heading.sin(), -heading.cos()];
    let p = position;
    LookAt {
        eye: [p[0] - f[0] * back, p[1] + up, p[2] - f[1] * back],
        target: [p[0] + f[0] * 40.0, p[1] + 1.0, p[2] + f[1] * 40.0],
        up: UP,
        fov_y: 0.9,
        near: 0.1,
    }
}

/// The start-grid camera: 14 m behind the pole slot (or the first start point) at `position`, 4.5 m up, looking down
/// the grid's `heading`.
pub fn grid(position: [f32; 3], heading: f32) -> LookAt {
    behind(position, heading, 14.0, 4.5)
}

/// A named still view around a model's `bounds` (none: a 2 m box): `front`, `side`, `top`, `low`, anything else
/// a three-quarter view.
pub fn named(bounds: Option<([f32; 3], [f32; 3])>, view: &str) -> LookAt {
    let (lo, hi) = bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
    let center: [f32; 3] = std::array::from_fn(|a| 0.5 * (lo[a] + hi[a]));
    let radius = (0..3).map(|a| (hi[a] - lo[a]).powi(2)).sum::<f32>().sqrt().max(0.1) * 0.5;
    let (yaw, pitch, k) = match view {
        "front" => (0.0f32, 0.1f32, 2.4f32),
        "side" => (std::f32::consts::FRAC_PI_2, 0.1, 2.4),
        "top" => (0.3, 1.2, 1.6),
        "low" => (0.6, 0.12, 1.3),
        _ => (0.75, 0.3, 1.9),
    };
    let d = radius * k;
    LookAt {
        eye: around(center, yaw, pitch, d),
        target: center,
        up: UP,
        fov_y: 0.7,
        near: (d * 0.002).clamp(0.02, 5.0),
    }
}

/// How the menus frame a car (GT2's GT Mode car view).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarFraming {
    /// The camera above the floor point, degrees (GT2: 9.67), and its distance, meters (GT2: 9.30).
    pub pitch_deg: f32,
    pub distance_m: f32,
    /// The lens: the picture's height in focal lengths (GT2: fy = 3.49 h).
    pub focal_per_height: f32,
    /// Where the floor point sits, a part of the height from the top (GT2: 0.78).
    pub floor_at: f32,
    /// A picture narrower than this (width / height) is framed on its width.
    pub fit_aspect: f32,
}

/// GT2's GT Mode car-view camera at `yaw` (radians; the camera at +z at 0, turning toward +x) for a picture of
/// `aspect` (width / height): `distance_m` from the floor point, `pitch_deg` above it, a lens of `focal_per_height`
/// picture heights (so the framing depends on the height only), aimed so the floor point sits `floor_at` of the
/// height from the top. A picture narrower than `fit_aspect` is framed on its width instead (as if it were
/// `width / fit_aspect` tall), so the car still fits across.
pub fn car_view(floor: [f32; 3], yaw: f32, aspect: f32, v: &CarFraming) -> LookAt {
    let pitch = v.pitch_deg.to_radians();
    let eye = around(floor, yaw, pitch, v.distance_m);
    // the focal length in picture heights
    let f = v.focal_per_height.max(0.1) * (aspect / v.fit_aspect.max(0.1)).min(1.0);
    let fov_y = 2.0 * (0.5 / f).atan();
    // the floor point lies (floor_at - 0.5) of the height under the middle: aim that much above it
    let lift = ((v.floor_at - 0.5) / f).atan();
    let e = -pitch + lift;
    let target = [
        eye[0] - e.cos() * yaw.sin(),
        eye[1] + e.sin(),
        eye[2] - e.cos() * yaw.cos(),
    ];
    LookAt {
        eye,
        target,
        up: UP,
        fov_y,
        near: 0.1,
    }
}

/// A turntable's angle: turns at `rate` (radians a second) while not paused; a long gap between frames (a stall,
/// the window hidden) turns it at most [`MAX_STEP`] seconds' worth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spin {
    pub yaw: f32,
    last: Option<f64>,
}

/// The longest frame gap that turns the turntable (seconds).
pub const MAX_STEP: f64 = 0.1;

impl Spin {
    pub fn new(yaw: f32) -> Spin {
        Spin { yaw, last: None }
    }

    /// The angle at `now`: turned by the time since the last call unless `paused`. The first call only starts the
    /// clock.
    pub fn advance(&mut self, now: f64, rate: f32, paused: bool) -> f32 {
        if let Some(t) = self.last
            && !paused
        {
            let dt = (now - t).clamp(0.0, MAX_STEP) as f32;
            self.yaw = (self.yaw + rate * dt).rem_euclid(std::f32::consts::TAU);
        }
        self.last = Some(now);
        self.yaw
    }

    /// Off screen: the clock stops, so the turntable does not jump when it comes back.
    pub fn hold(&mut self) {
        self.last = None;
    }
}

/// The turn rate of one turn in `seconds_per_turn` (at least half a second), radians a second.
pub fn rate(seconds_per_turn: f32) -> f32 {
    std::f32::consts::TAU / seconds_per_turn.max(0.5)
}

#[cfg(test)]
mod tests;
