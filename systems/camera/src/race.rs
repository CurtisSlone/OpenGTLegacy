//! The race's player cameras: one per view, each watching its player's car,
//! stepped once a tick on the race world. They read the clock, the cars' drawn poses and each view's controls, and
//! write each view's shot and mirror; nothing else of the race is seen, so they run the same whichever physics model
//! drives the cars.
//!
//! A view shows one of three player views, changed by a press: chase near, chase far, in the car. Look back, held,
//! turns the view round. While the race's hold runs the start's fly-by plays. With one view and the in-car view the
//! rear-view mirror has a shot of its own. The rules are GT2's race camera (its race overlay's player camera, start
//! fly-by and mirror pass), in reals; a title's own numbers come in the
//! [`RaceSetup`], and the defaults are GT2's.

use race_state::{Phase, RaceWorld, Shot, ShotKind};

use crate::math::{self, M3, V3};
use crate::shots::{self, ChaseOffset, Lag, LagGains, Mount, Subject};

const TURN: f64 = core::f64::consts::TAU;

/// GT2's angle unit: 4096 to the turn.
fn turns4096(a: f64) -> f64 {
    a / 4096.0 * TURN
}

/// Meters from GT2's course unit (65,536 to the meter).
fn meters(x: f64) -> f64 {
    x / 65536.0
}

/// A player's view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayerView {
    InCar,
    #[default]
    ChaseNear,
    ChaseFar,
}

impl PlayerView {
    /// The view a press of view change goes to: chase near, chase far, in the car, again.
    pub fn next(self) -> PlayerView {
        match self {
            PlayerView::ChaseNear => PlayerView::ChaseFar,
            PlayerView::ChaseFar => PlayerView::InCar,
            PlayerView::InCar => PlayerView::ChaseNear,
        }
    }
}

/// A lens: a pinhole in units of half the picture's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    /// The distance from the pinhole to the picture.
    pub focal: f64,
    /// Half the picture's width and height at that distance (GT2's race: the 320 x 264 window, 1 and 0.825).
    pub half: [f64; 2],
    /// Where the picture's center is, off the axis, at that distance: x right, y up.
    pub center: [f64; 2],
    /// How much wider than square a pixel is drawn.
    pub x_scale: f64,
}

impl Lens {
    pub fn fov_y(&self) -> f64 {
        2.0 * (self.half[1] / self.focal).atan()
    }

    /// The picture's center off the axis, as tangents.
    pub fn shift(&self) -> [f64; 2] {
        self.center.map(|c| c / self.focal)
    }

    /// The level of detail's zoom: the tangent of half the wider field of view.
    pub fn lod_zoom(&self) -> f64 {
        self.half[0].max(self.half[1]) / self.focal
    }

    /// The same lens at another focal length.
    pub fn at(self, focal: f64) -> Lens {
        Lens { focal, ..self }
    }

    /// GT2's race lens of projection distance `h` pixels (its field-of-view option: 277, 216 or 190), the picture
    /// 320 pixels wide, a window of 320 x 264 (132 high in split screen) drawn into a 4:3 picture.
    pub fn gt2(h: f64, split: bool) -> Lens {
        Lens {
            focal: h / 160.0,
            half: [1.0, if split { 66.0 } else { 132.0 } / 160.0],
            center: [0.0, 0.0],
            x_scale: 1.1,
        }
    }
}

/// The rear-view mirror: a view from just behind the in-car eye, looking back, drawn mirrored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    /// Up and back from the in-car eye along the eye's own axes, meters.
    pub up_m: f64,
    pub back_m: f64,
    /// Pitched by this from the in-car view, radians (minus is down).
    pub pitch: f64,
    pub lens: Lens,
}

impl Default for Mirror {
    /// GT2's (`80029480`): 0.2 m up, 0.5 m back, 32/4096 turn down; 120 x 32 pixels at projection distance 120.
    fn default() -> Mirror {
        Mirror {
            up_m: 0.2,
            back_m: 0.5,
            pitch: -turns4096(32.0),
            lens: Lens {
                focal: 2.0,
                half: [1.0, 16.0 / 60.0],
                center: [0.0, 0.0],
                x_scale: 32.0 / 120.0 * 4.0 / 3.0,
            },
        }
    }
}

/// The start's fly-by, in three parts by the time left in the hold: it flies in toward the car's front, circles
/// to behind the car, then zooms into the player's view as the race starts. Times are seconds left, angles radians,
/// focal lengths as [`Lens::focal`]; where a part moves from one value to another the pair is (at its start, at its
/// end).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyBy {
    /// The fly-in: from the hold's start until `fly_end_s` left (it then waits there until `orbit_s`).
    pub fly_end_s: f64,
    /// The point it looks from: this far above the car, then along the turned camera's back axis.
    pub fly_up_m: f64,
    /// Its distance at the end; at the start it is `fly_speed` x (the hold's length less `orbit_s`).
    pub fly_back_m: f64,
    pub fly_speed: f64,
    /// Pitched over the car by this.
    pub fly_pitch: [f64; 2],
    /// Then tilted down by this.
    pub fly_tilt: [f64; 2],
    pub fly_focal: [f64; 2],
    pub fly_center: [f64; 2],
    /// The orbit: from `orbit_s` left, moving until `orbit_end_s`.
    pub orbit_s: f64,
    pub orbit_end_s: f64,
    pub orbit_up_m: f64,
    pub orbit_back_m: [f64; 2],
    /// Turned round the car by this yaw and this pitch.
    pub orbit_yaw: [f64; 2],
    pub orbit_pitch: [f64; 2],
    /// Then the camera turned by this yaw and tilted by this pitch.
    pub orbit_turn: [[f64; 2]; 2],
    pub orbit_focal: f64,
    /// The zoom: the last `zoom_s`, the player's view zoomed from `zoom_focal` to the player's lens.
    pub zoom_s: f64,
    pub zoom_focal: f64,
}

impl Default for FlyBy {
    /// GT2's (`80010608`; the hold counts fields, 60 a second).
    fn default() -> FlyBy {
        let f = |fields: f64| fields / 60.0;
        FlyBy {
            fly_end_s: f(138.0),
            fly_up_m: meters(52428.0),
            fly_back_m: meters(f64::from(0x5D4BC)),
            fly_speed: meters(19660.0) * 60.0,
            fly_pitch: [turns4096(170.0), turns4096(24.0)],
            fly_tilt: [0.0, -turns4096(80.0)],
            fly_focal: [921.0 / 160.0, 450.0 / 160.0],
            fly_center: [0.0, 0.5],
            orbit_s: f(120.0),
            orbit_end_s: f(66.0),
            orbit_up_m: meters(19660.0),
            orbit_back_m: [meters(f64::from(0x28000)), meters(f64::from(0x354BC))],
            orbit_yaw: [turns4096(1472.0), 0.0],
            orbit_pitch: [0.0, turns4096(170.0)],
            orbit_turn: [[turns4096(140.0), 0.0], [-turns4096(256.0), 0.0]],
            orbit_focal: 1.0,
            zoom_s: f(60.0),
            zoom_focal: 921.0 / 160.0,
        }
    }
}

/// The chase camera turning with the car's travel (GT2's chase option 1): once the car moves at `min_speed_mps` or
/// more over the ground, the lag spring's yaw is drawn toward the direction it travels, with these gains, instead of
/// the way it points. The pitch keeps the usual gains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Travel {
    pub yaw: (f64, f64),
    pub min_speed_mps: f64,
}

impl Default for Travel {
    /// GT2's (`8003E890`, option 1): 100 /s^2 and 20 /s, from 2,276/4,096 m/s.
    fn default() -> Travel {
        Travel {
            yaw: (100.0, 20.0),
            min_speed_mps: 2276.0 / 4096.0,
        }
    }
}

/// A floor under the chase cameras: the eye stays at least `height_m` over the course below it, the view pitched up
/// as far as that needs (the lag spring itself is left as it is). GT2 has none; the modern physics' chase camera
/// had one of 0.3 m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floor {
    pub height_m: f64,
}

/// The course's height (y, meters) under a place, for a car: `None` where there is no course. The camera asks for
/// the place its eye would be, at the car's own height.
pub type Ground<'a> = &'a dyn Fn(usize, V3) -> Option<f64>;

/// What does not change during a race.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RaceSetup {
    /// Chase near and far, one view and split screen.
    pub chase: [ChaseOffset; 2],
    pub split_chase: [ChaseOffset; 2],
    /// Split screen's chase views are pitched by this more (GT2: 32/4096 turn).
    pub split_pitch: f64,
    /// The in-car eye on the car.
    pub in_car: Mount,
    pub lag: LagGains,
    /// Some: the chase camera turns with the car's travel.
    pub travel: Option<Travel>,
    /// Some: the chase cameras keep over the ground.
    pub floor: Option<Floor>,
    pub lens: Lens,
    pub split_lens: Lens,
    /// None: no mirror.
    pub mirror: Option<Mirror>,
    /// None: no fly-by (the hold shows the player's view).
    pub fly_by: Option<FlyBy>,
}

impl RaceSetup {
    /// GT2's set-up with a title's chase offsets and player lens (projection distance `h` pixels).
    pub fn gt2(chase: [ChaseOffset; 2], split_chase: [ChaseOffset; 2], h: f64) -> RaceSetup {
        RaceSetup {
            chase,
            split_chase,
            split_pitch: turns4096(32.0),
            in_car: Mount {
                offset: [0.0, meters(52428.0), 0.0],
                inside: true,
                ..Mount::default()
            },
            lag: LagGains::default(),
            travel: None,
            floor: None,
            lens: Lens::gt2(h, false),
            split_lens: Lens::gt2(h, true),
            mirror: Some(Mirror::default()),
            fly_by: Some(FlyBy::default()),
        }
    }
}

/// One view's camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerCamera {
    pub view: PlayerView,
    /// The car watched, by car row.
    pub target: usize,
    pub look_back: bool,
    /// The eye is in the watched car: the in-car view (looking back too) or the fly-by's zoom into it.
    pub inside: bool,
    last: Option<(ShotKind, u32, bool)>,
}

/// The race's player cameras and the cars' lag springs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceCameras {
    pub views: Vec<PlayerCamera>,
    lags: Vec<Lag>,
    /// Each car's drawn place at the last step, for its travel.
    places: Vec<V3>,
}

/// A pose and a lens, before it is a shot.
struct Pose {
    eye: V3,
    axes: M3,
    lens: Lens,
    kind: ShotKind,
    /// The in-car view, looking forward: the mirror is drawn.
    mirror: bool,
    /// The eye is in the car.
    inside: bool,
}

/// `a` to `b` by `u` from 0 to 1.
fn lerp(ab: [f64; 2], u: f64) -> f64 {
    ab[0] + (ab[1] - ab[0]) * u
}

impl RaceCameras {
    /// `views` views, view k watching car k, each starting on `start`.
    pub fn new(views: usize, start: PlayerView) -> RaceCameras {
        RaceCameras {
            views: (0..views)
                .map(|k| PlayerCamera {
                    view: start,
                    target: k,
                    ..PlayerCamera::default()
                })
                .collect(),
            lags: Vec::new(),
            places: Vec::new(),
        }
    }

    /// The cameras' own state as text, a line per view and per car (the camera dump's part: it holds no physics, so
    /// it reads the same whichever physics model drove the cars).
    pub fn dump(&self) -> String {
        let mut s = String::new();
        for (v, c) in self.views.iter().enumerate() {
            s += &format!("camera view {v} {c:?}\n");
        }
        for (k, l) in self.lags.iter().enumerate() {
            s += &format!("camera lag {k} {l:?} at {:?}\n", self.places.get(k));
        }
        s
    }

    /// A car's lag spring as the last step left it.
    pub fn lag(&self, car: usize) -> Option<&Lag> {
        self.lags.get(car)
    }

    /// One tick: the controls, the lag springs, then each view's shot and mirror into the world's camera columns.
    /// No ground: a floor in the set-up is not kept ([`RaceCameras::step_on`]).
    pub fn step(&mut self, s: &RaceSetup, world: &mut RaceWorld) {
        self.step_on(s, world, &|_, _| None);
    }

    /// One tick with the course's height for the set-up's floor.
    pub fn step_on(&mut self, s: &RaceSetup, world: &mut RaceWorld, ground: Ground) {
        let RaceWorld {
            game,
            physics,
            input,
            camera,
            ..
        } = world;
        let clock = game.clock;
        let motion = &physics.motion.rows;
        let axes: Vec<(f64, f64)> = motion.iter().map(|m| math::yaw_pitch(&m.rotation)).collect();
        if self.lags.len() != motion.len() {
            self.lags = axes.iter().map(|&(y, p)| Lag::settled(y, p)).collect();
        } else if !clock.paused {
            for (k, (lag, &(y, p))) in self.lags.iter_mut().zip(&axes).enumerate() {
                let travel = s.travel.zip(self.places.get(k)).and_then(|(t, &was)| {
                    let d = math::sub(motion[k].position, was);
                    let speed = d[0].hypot(d[2]) / clock.dt_s;
                    (clock.dt_s > 0.0 && speed >= t.min_speed_mps).then_some((t, (-d[0]).atan2(-d[2])))
                });
                match travel {
                    Some((t, aim)) => {
                        let g = LagGains { yaw: t.yaw, ..s.lag };
                        lag.step_toward(&g, aim, y, p, clock.dt_s);
                    }
                    None => lag.step(&s.lag, y, p, clock.dt_s),
                }
            }
        }
        if !clock.paused || self.places.len() != motion.len() {
            self.places = motion.iter().map(|m| m.position).collect();
        }
        let split = self.views.len() > 1;
        for (v, cam) in self.views.iter_mut().enumerate() {
            let c = input.controls.rows.get(v).copied().unwrap_or_default();
            if !clock.paused {
                cam.look_back = c.look_back;
                if c.view_change {
                    cam.view = cam.view.next();
                }
            }
            let shot = motion.get(cam.target).map(|m| {
                let car = Car {
                    row: cam.target,
                    position: m.position,
                    axes: m.rotation,
                    lag: self.lags[cam.target],
                };
                let hold = clock.phase == Phase::Hold && clock.hold_left_s > 0.0;
                let pose = match s.fly_by.as_ref().filter(|_| hold) {
                    Some(f) => fly_by(s, f, cam, &car, split, (clock.hold_left_s, clock.hold_s), ground),
                    None => {
                        let lens = if split { s.split_lens } else { s.lens };
                        player(s, cam, &car, split, lens, ground)
                    }
                };
                cam.inside = pose.inside;
                let target = u32::try_from(cam.target).unwrap_or(u32::MAX);
                let key = (pose.kind, target, cam.look_back);
                let cut = cam.last != Some(key);
                cam.last = Some(key);
                let mirror = s
                    .mirror
                    .filter(|_| pose.mirror && !split)
                    .map(|m| mirror(&m, &pose, target));
                (shot(&pose, target, cut), mirror)
            });
            let (shot, mirror) = shot.map_or((None, None), |(a, b)| (Some(a), b));
            if let Some(row) = camera.shot.rows.get_mut(v) {
                *row = shot;
            }
            if let Some(row) = camera.mirror.rows.get_mut(v) {
                *row = mirror;
            }
        }
    }
}

/// The watched car this tick.
struct Car {
    /// Its row.
    row: usize,
    position: V3,
    axes: M3,
    lag: Lag,
}

/// The player's view with `lens`.
fn player(s: &RaceSetup, cam: &PlayerCamera, car: &Car, split: bool, lens: Lens, ground: Ground) -> Pose {
    match cam.view {
        PlayerView::InCar => {
            let mount = Mount {
                turn: [if cam.look_back { TURN / 2.0 } else { 0.0 }, 0.0, 0.0],
                ..s.in_car
            };
            let subject = Subject {
                position: car.position,
                axes: car.axes,
                lap: 0,
                distance_m: 0.0,
                place: 0,
                radius_m: 0.0,
                half_width_m: 0.0,
            };
            let v = shots::on_board(&mount, 0.0, &subject, lens.focal);
            Pose {
                eye: v.eye,
                axes: v.axes,
                lens,
                kind: ShotKind::OnBoard(0),
                mirror: !cam.look_back,
                inside: true,
            }
        }
        PlayerView::ChaseNear | PlayerView::ChaseFar => {
            let near = cam.view == PlayerView::ChaseNear;
            let o = match (split, near) {
                (false, true) => s.chase[0],
                (false, false) => s.chase[1],
                (true, true) => s.split_chase[0],
                (true, false) => s.split_chase[1],
            };
            let (yaw, pitch) = math::yaw_pitch(&car.axes);
            let (mut yaw, mut pitch) = (yaw - car.lag.yaw_lag, pitch - car.lag.pitch_lag);
            if cam.look_back {
                yaw += TURN / 2.0;
                pitch = -pitch;
            }
            if split {
                pitch += s.split_pitch;
            }
            let at = |pitch: f64| {
                let axes = math::euler(yaw, pitch, 0.0);
                (
                    math::add(car.position, math::apply(&axes, [0.0, o.up_m, o.back_m])),
                    axes,
                )
            };
            let (mut eye, mut axes) = at(pitch);
            if let Some(f) = s.floor
                && let Some(y) = ground(car.row, [eye[0], car.position[1], eye[2]])
                && let Some(p) = floored(pitch, o, y + f.height_m - car.position[1])
            {
                (eye, axes) = at(p);
            }
            Pose {
                eye,
                axes,
                lens,
                kind: ShotKind::Chase(u8::from(!near)),
                mirror: false,
                inside: false,
            }
        }
    }
}

/// The pitch nearest `pitch` that keeps a chase eye at `o` at least `need` meters over the car (the eye is
/// `up cos p + back sin p` over it), or `None` when `pitch` does already. Out of reach, the highest it can be.
fn floored(pitch: f64, o: ChaseOffset, need: f64) -> Option<f64> {
    let over = |p: f64| o.up_m * p.cos() + o.back_m * p.sin();
    if over(pitch) >= need {
        return None;
    }
    let r = o.up_m.hypot(o.back_m);
    let top = o.back_m.atan2(o.up_m);
    if need >= r {
        return Some(top);
    }
    let w = (need / r).acos();
    let (lo, hi) = (top - w, top + w);
    let near = |p: f64| math::angle_diff(pitch, p).abs();
    Some(if near(lo) <= near(hi) { lo } else { hi })
}

/// The fly-by with `left` seconds of a `total` second hold to go (`hold` is the pair `(left, total)`).
fn fly_by(
    s: &RaceSetup,
    f: &FlyBy,
    cam: &PlayerCamera,
    car: &Car,
    split: bool,
    hold: (f64, f64),
    ground: Ground,
) -> Pose {
    let (left, total) = hold;
    let base = if split { s.split_lens } else { s.lens };
    let (yaw, pitch) = math::yaw_pitch(&car.axes);
    if left < f.zoom_s {
        let u = left / f.zoom_s;
        let focal = base.focal + (f.zoom_focal - base.focal) * u;
        let p = player(s, cam, car, split, base.at(focal), ground);
        return Pose {
            kind: ShotKind::FlyBy,
            ..p
        };
    }
    // u runs from 1 at a part's start to 0 at its end; the pairs are (at the start, at the end)
    let at = |pair: [f64; 2], u: f64| lerp([pair[1], pair[0]], u);
    if left < f.orbit_s {
        let span = f.orbit_s - f.orbit_end_s;
        let u = if span > 0.0 {
            ((left - f.orbit_end_s) / span).max(0.0)
        } else {
            0.0
        };
        let m = math::euler(yaw + at(f.orbit_yaw, u), pitch + at(f.orbit_pitch, u), 0.0);
        let center = math::add(car.position, [0.0, f.orbit_up_m, 0.0]);
        let eye = math::add(center, math::apply(&m, [0.0, 0.0, at(f.orbit_back_m, u)]));
        let axes = math::mul(&m, &math::euler(at(f.orbit_turn[0], u), at(f.orbit_turn[1], u), 0.0));
        return Pose {
            eye,
            axes,
            lens: base.at(f.orbit_focal),
            kind: ShotKind::FlyBy,
            mirror: false,
            inside: false,
        };
    }
    let span = total - f.fly_end_s;
    let u = if span > 0.0 {
        ((left - f.fly_end_s) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let far = f.fly_speed * (total - f.orbit_s);
    let m = math::euler(yaw + TURN / 2.0, pitch + at(f.fly_pitch, u), 0.0);
    let center = math::add(car.position, [0.0, f.fly_up_m, 0.0]);
    let eye = math::add(center, math::apply(&m, [0.0, 0.0, lerp([f.fly_back_m, far], u)]));
    let axes = math::mul(&m, &math::euler(0.0, at(f.fly_tilt, u), 0.0));
    Pose {
        eye,
        axes,
        lens: Lens {
            // (split screen's picture is half as high: the same shift is half as far)
            center: f.fly_center.map(|c| c * base.half[1] / s.lens.half[1]),
            ..base.at(at(f.fly_focal, u))
        },
        kind: ShotKind::FlyBy,
        mirror: false,
        inside: false,
    }
}

fn shot(p: &Pose, target: u32, cut: bool) -> Shot {
    Shot {
        eye: p.eye,
        axes: p.axes,
        fov_y: p.lens.fov_y(),
        shift: p.lens.shift(),
        x_scale: p.lens.x_scale,
        lod_zoom: p.lens.lod_zoom(),
        kind: p.kind,
        target,
        cut,
    }
}

/// The mirror's shot of an in-car pose: up and back along the eye's axes, pitched, its back axis turned round.
fn mirror(m: &Mirror, p: &Pose, target: u32) -> Shot {
    let eye = math::add(p.eye, math::apply(&p.axes, [0.0, m.up_m, m.back_m]));
    let mut axes = math::mul(&p.axes, &math::euler(0.0, m.pitch, 0.0));
    for row in &mut axes {
        row[2] = -row[2];
    }
    Shot {
        eye,
        axes,
        fov_y: m.lens.fov_y(),
        shift: m.lens.shift(),
        x_scale: m.lens.x_scale,
        lod_zoom: m.lens.lod_zoom(),
        kind: ShotKind::OnBoard(0),
        target,
        cut: false,
    }
}

#[cfg(test)]
mod tests;
