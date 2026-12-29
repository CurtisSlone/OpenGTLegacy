//! The cameras themselves: where the eye is, where it looks and how far it is zoomed, for a course row and for the
//! views from a car (GT2's `800111A8` follow, `800112C4` fixed, `80011568` tracking, `800113C0` on-board,
//! `800103C0` chase), in reals.

use crate::math::{self, M3, V3};
use crate::rows::Path;

/// A camera for one tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The eye, meters, course space.
    pub eye: V3,
    /// The camera's axes ([`crate::math`]: columns right, up, back).
    pub axes: M3,
    /// The zoom ([`crate::rows`]: focal length in half picture widths of a 4:3 picture).
    pub focal: f64,
}

impl View {
    /// The vertical field of view of a 4:3 picture, radians.
    pub fn fov_y(&self) -> f64 {
        2.0 * (0.75 / self.focal).atan()
    }
}

/// The car a camera watches, this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Subject {
    /// Where the car is drawn, meters, course space.
    pub position: V3,
    /// The car's axes ([`crate::math`]: columns right, up, back; the front is minus the back axis).
    pub axes: M3,
    /// The lap the car is on (0 before it first crosses the line) and its distance along the route, meters.
    pub lap: i32,
    pub distance_m: f64,
    /// Race position, 1 = first.
    pub place: u8,
    /// The radius of the car model's bounding sphere, meters (the tracking zoom keeps it one size on screen).
    pub radius_m: f64,
    /// Half the car's width, meters (the side mounts sit outside it).
    pub half_width_m: f64,
}

/// The height above the car's drawn position a follow or tracking camera aims at, meters (GT2: 52,428 / 65,536).
pub const AIM_UP_M: f64 = 0.8;

fn aim(target: V3, eye: V3) -> V3 {
    [target[0] - eye[0], target[1] + AIM_UP_M - eye[1], target[2] - eye[2]]
}

/// A follow camera at progress `u` (0..1).
pub fn follow(focal: [f64; 2], path: &Path, u: f64, target: V3) -> View {
    let eye = path.point(u);
    View { eye, axes: math::look_along(aim(target, eye)), focal: focal[0] + (focal[1] - focal[0]) * u }
}

/// A fixed camera.
pub fn fixed(eye: V3, yaw: f64, pitch: f64, roll: f64, focal: f64) -> View {
    View { eye, axes: math::euler(yaw, pitch, roll), focal }
}

/// A tracking camera at progress `u`: the zoom that shows the car's radius as `fill` half picture widths, held to
/// at most `focal_max`, then at least `focal_min`.
pub fn tracking(focal_max: f64, focal_min: f64, fill: f64, path: &Path, u: f64, target: V3, radius_m: f64) -> View {
    let eye = path.point(u);
    let d = aim(target, eye);
    let wanted = if radius_m > 0.0 { fill * math::length(d) / radius_m } else { f64::INFINITY };
    let focal = if focal_max < wanted {
        focal_max
    } else if wanted < focal_min {
        focal_min
    } else {
        wanted
    };
    View { eye, axes: math::look_along(d), focal }
}

/// Which side of the car a mount sits on: its x is then the car's half width plus the table's gap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    None,
    Left,
    Right,
}

/// A view fixed to the car: the car's axes turned by `turn` (yaw, pitch, roll), the eye `offset` along the turned
/// axes from the car's drawn position, then the camera turned by `tilt`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mount {
    pub offset: V3,
    pub turn: [f64; 3],
    pub tilt: [f64; 3],
    pub side: Side,
    /// The mount ignores the car's rotation (GT2's overhead view: straight above, the course's north up).
    pub level: bool,
    /// The view is from inside the car (the car's own body is not drawn, the in-car sound mix plays).
    pub inside: bool,
}

/// The mounts of a race and the gap of the side mounts outside the car's half width, meters (GT2: 19,660 /
/// 65,536 = 0.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Mounts {
    pub rows: Vec<Mount>,
    pub side_gap_m: f64,
}

impl Mount {
    /// A mount from a title's stored row: lengths `unit_m` meters a unit, angles `turn_units` to the turn.
    pub fn from_units(offset: [i32; 3], turn: [i16; 3], tilt: [i16; 3], unit_m: f64, turn_units: f64) -> Mount {
        let a = |v: [i16; 3]| v.map(|x| f64::from(x) / turn_units * core::f64::consts::TAU);
        Mount {
            offset: offset.map(|x| f64::from(x) * unit_m),
            turn: a(turn),
            tilt: a(tilt),
            ..Mount::default()
        }
    }
}

/// The view from mount `m` of a car.
pub fn on_board(m: &Mount, side_gap_m: f64, car: &Subject, focal: f64) -> View {
    let mut offset = m.offset;
    match m.side {
        Side::None => {}
        Side::Left => offset[0] = -(car.half_width_m + side_gap_m),
        Side::Right => offset[0] = car.half_width_m + side_gap_m,
    }
    let base = if m.level { math::IDENTITY } else { car.axes };
    let turned = math::mul(&base, &math::euler(m.turn[0], m.turn[1], m.turn[2]));
    View {
        eye: math::add(car.position, math::apply(&turned, offset)),
        axes: math::mul(&turned, &math::euler(m.tilt[0], m.tilt[1], m.tilt[2])),
        focal,
    }
}

/// The chase camera's lag: the camera turns to the car's heading and pitch through a spring and damper, so it
/// trails the car in a corner (GT2's `8003E890`, the gains of camera option 0: yaw 30 /s^2 and 10 /s, pitch 20
/// /s^2 and 10 /s). One per car; stepped once a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lag {
    yaw: f64,
    yaw_rate: f64,
    last_acc: f64,
    pitch: f64,
    pitch_rate: f64,
    /// How far the camera's yaw and pitch trail the car's now, radians.
    pub yaw_lag: f64,
    pub pitch_lag: f64,
}

/// The lag spring's gains: (stiffness /s^2, damping /s) for yaw and for pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LagGains {
    pub yaw: (f64, f64),
    pub pitch: (f64, f64),
}

impl Default for LagGains {
    fn default() -> LagGains {
        LagGains { yaw: (30.0, 10.0), pitch: (20.0, 10.0) }
    }
}

impl Lag {
    /// A settled spring behind a car with these angles (a race start, a replay seek).
    pub fn settled(yaw: f64, pitch: f64) -> Lag {
        Lag { yaw, pitch, ..Lag::default() }
    }

    /// One step of `dt` seconds toward the car's yaw and pitch (GT2's order: the yaw rate by the mean of this and
    /// the last step's acceleration, then the angle; the pitch rate by this step's, then the angle).
    pub fn step(&mut self, g: &LagGains, yaw: f64, pitch: f64, dt: f64) {
        self.step_toward(g, yaw, yaw, pitch, dt);
    }

    /// One step with the spring's yaw drawn toward `aim` rather than the car's `yaw` (GT2's chase option 1 aims at
    /// the car's direction of travel); the lag is still measured from the car's yaw.
    pub fn step_toward(&mut self, g: &LagGains, aim: f64, yaw: f64, pitch: f64, dt: f64) {
        let acc = math::angle_diff(aim, self.yaw) * g.yaw.0 - self.yaw_rate * g.yaw.1;
        self.yaw_rate += dt * (self.last_acc + acc) / 2.0;
        self.last_acc = acc;
        self.yaw = math::angle_diff(self.yaw + self.yaw_rate * dt, 0.0);
        self.yaw_lag = math::angle_diff(yaw, self.yaw);
        let acc = math::angle_diff(pitch, self.pitch) * g.pitch.0 - self.pitch_rate * g.pitch.1;
        self.pitch_rate += acc * dt;
        self.pitch = math::angle_diff(self.pitch + self.pitch_rate * dt, 0.0);
        self.pitch_lag = math::angle_diff(pitch, self.pitch);
    }
}

/// A chase camera's place behind the car: meters up and back along the camera's own axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChaseOffset {
    pub up_m: f64,
    pub back_m: f64,
}

/// The chase camera: at the car, turned to its yaw and pitch less the lags (the spring's own angles), no roll, then
/// up and back. (GT2 adds its pitch lag: its spring runs on the physics' pitch, which has the other sign.)
pub fn chase(o: ChaseOffset, car: &Subject, yaw_lag: f64, pitch_lag: f64, focal: f64) -> View {
    let (yaw, pitch) = math::yaw_pitch(&car.axes);
    let axes = math::euler(yaw - yaw_lag, pitch - pitch_lag, 0.0);
    View { eye: math::add(car.position, math::apply(&axes, [0.0, o.up_m, o.back_m])), axes, focal }
}

#[cfg(test)]
mod tests;
