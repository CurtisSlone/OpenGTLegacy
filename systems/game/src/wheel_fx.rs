//! Wheel effects (WHEELFX): the race's pool of tire smoke and dust puffs, stepped once per game
//! tick from the race world's cars, read only: the render pose and wheel places, and each wheel's effects (whichever
//! physics runs writes them): the surface class under it (every title's course codes are GT2's classes by then: 0
//! tarmac, 1 kerb, 2 grass, 3 gravel and sand, 4 off road, 5 dirt), GT2's smoke intensity byte (the emitter
//! `8004269C`) and the slip ratio. The drawing reads the pool's puffs from the snapshot ([`draw::wheelfx`]).
//!
//! * **Render only.** Nothing here is read by the physics, the game's state, its dump or hash, or the recording:
//!   the pool lives beside the race and only goes into the draw snapshot. Replays and hashes are unchanged.
//! * **Deterministic and rate free.** One step per game tick (30 a second), whatever the display rate; every random
//!   choice is a hash of (step, car, wheel, puff, draw), nothing reads the clock. The same race gives the same puffs.
//! * **Rules** (GT2's, GT3's, and GT4's same table
//!   `00620348`): tarmac smokes when a wheel slides or spins (GT2's intensity 128 and
//!   up, or the wheel's own slide angle and slip ratio), dirt raises dust from spin, slide and plain speed,
//!   less on gravel and sand and little on grass. On a snow course (the course
//!   physics' `snow`: GT4's course type 3, whose snow roads store dirt) the dirt sprays snow instead, as GT4 swaps
//!   its smoke table's dirt row for its snow row 11 there: the same strength, GT4's snow motion, a near-white color.

use std::sync::Arc;

use draw::wheelfx::{
    DUST_COLOR, GRASS_DUST_COLOR, GRAVEL_DUST_COLOR, Puff, PuffKind, SMOKE_COLOR, SNOW_COLOR, hash3, unit,
};

/// The most puffs alive (all cars together); the oldest is reused when full (GT2 and GT3 keep 256).
pub const POOL: usize = 512;
/// Seconds per game tick.
const DT: f32 = crate::TICK_RATE.tick_seconds() as f32;
/// GT2's intensity is 0 on the ticks its emit pulse skips: the last value is held this many ticks.
const HOLD_TICKS: u8 = 4;
/// A wheel moving more than this in one tick is a jump (a restart, a reset): the pool starts again.
const JUMP_M: f32 = 15.0;

/// Tarmac smoke: puffs a tick per wheel at full strength.
pub const SMOKE_RATE: f32 = 0.9;
/// The wheel's spin: the slip ratio from `SPIN_FROM` (none) over `SPIN_SPAN` (full).
pub const SPIN_FROM: f32 = 0.12;
pub const SPIN_SPAN: f32 = 0.4;
/// The wheel's slide: its slip angle from `SLIDE_DEG[0]` to `SLIDE_DEG[1]`, times its sideways speed from
/// `SLIDE_MS[0]` to `SLIDE_MS[1]` m/s.
pub const SLIDE_DEG: [f32; 2] = [7.0, 25.0];
pub const SLIDE_MS: [f32; 2] = [1.0, 5.0];
/// GT2's own trigger: an intensity of 128 or more (its spawn test) gives at least this strength.
pub const GT2_SMOKE: f32 = 0.4;
/// Smoke puffs: start radius (m), growth (m/s; GT3's 2.4 x 0.9..1.1), its slowing a second, the largest radius,
/// the rise (m/s; GT3's 0.9 x 0.94..1.24), the share of the wheel's velocity kept and the air's drag a second, the
/// life (ticks), the coverage at its peak (at full strength; GT2's col / 128 at most 1).
pub const SMOKE_R: [f32; 2] = [0.25, 0.4];
pub const SMOKE_GROW: [f32; 2] = [2.15, 2.65];
pub const SMOKE_GROW_SLOW: f32 = 0.9;
pub const SMOKE_R_MAX: f32 = 2.6;
pub const SMOKE_RISE: [f32; 2] = [0.85, 1.1];
pub const SMOKE_INHERIT: [f32; 2] = [0.2, 0.45];
pub const SMOKE_DRAG: f32 = 2.5;
pub const SMOKE_LIFE: [u16; 2] = [22, 40];
pub const SMOKE_COVER: [f32; 2] = [0.25, 0.45];

/// Dust: puffs a tick per wheel at full strength, and the strength's parts: spin from GT2's
/// intensity over `DUST_INTENSITY_BASE` (a rolling wheel on dirt reads about 120), the slide over `DUST_SLIDE_MS`
/// m/s x `DUST_SLIDE_SHARE`, the speed over `DUST_SPEED_MS` m/s x `DUST_SPEED_SHARE`, at most `DUST_MAX`.
pub const DUST_RATE: f32 = 0.8;
pub const DUST_INTENSITY_BASE: f32 = 125.0;
pub const DUST_SLIDE_MS: f32 = 6.0;
pub const DUST_SLIDE_SHARE: f32 = 0.7;
pub const DUST_SPEED_MS: f32 = 25.0;
pub const DUST_SPEED_SHARE: f32 = 0.8;
pub const DUST_MAX: f32 = 1.2;
/// The spin's share of the dust strength (a wheel spinning on the spot raises less than a car sliding past).
pub const DUST_SPIN_SHARE: f32 = 0.6;
/// The surface's share of the dust (by GT2 class 0..7): grass little, gravel and sand half, off road and dirt all.
pub const DUST_SURFACE: [f32; 8] = [0.0, 0.0, 0.25, 0.55, 1.0, 1.0, 0.0, 0.0];
/// Dust puffs: start radius, growth (m/s) and its slowing, the largest, the
/// share of the wheel's velocity kept, thrown back (m/s), up (m/s), across (either way, m/s), the drag a second, the
/// rise (m/s^2, warm dust), the life (ticks), the peak coverage and its gain at speed.
pub const DUST_R: [f32; 2] = [0.45, 0.8];
pub const DUST_GROW: [f32; 2] = [1.5, 3.0];
pub const DUST_GROW_SLOW: f32 = 1.0;
pub const DUST_R_MAX: f32 = 3.5;
pub const DUST_INHERIT: [f32; 2] = [0.4, 0.75];
pub const DUST_BACK: [f32; 2] = [0.5, 2.0];
pub const DUST_UP: [f32; 2] = [0.3, 1.2];
pub const DUST_SIDE: f32 = 0.8;
pub const DUST_DRAG: f32 = 1.6;
pub const DUST_RISE: f32 = 0.35;
pub const DUST_LIFE: [u16; 2] = [45, 90];
pub const DUST_COVER: [f32; 2] = [0.26, 0.42];
pub const DUST_SPEED_COVER: f32 = 1.0;
/// A puff raised standing still keeps this share of its coverage (the speed's share adds `DUST_SPEED_COVER`).
pub const DUST_STILL_COVER: f32 = 0.6;
/// Snow spray (dirt on a snow course; GT4's smoke table `00620348` row 11 against its dirt row 4: size 0.70 m both,
/// growth 4.0 against 3.0 m/s, rise 0.50 against 0.15 m/s, gravity 0.5 against 0 (x 9.81 m/s^2, RaceSmoke__update),
/// spin 30 deg/s, fade 0.1 and period 40 both, the +0x500 word 0.5 against 1.0). What it shares with GT4's dirt row
/// it takes from the dust here (start radius, life, throw, drag, rate and strength), so the snow differs from the
/// dirt where GT4's does: growth `SNOW_GROW` (4.0 x 0.9..1.1, as the smoke's), the rise thrown up `SNOW_UP` (0.5 x
/// GT4's 0.94..1.24 speed jitter, 003E75E8), pulled down at `SNOW_GRAVITY` m/s^2 (it falls back and rolls
/// along the ground instead of the dust's warm rise), and a still puff's coverage `SNOW_STILL_COVER` (half the
/// dust's: the row's +0x500 word, the share of a weak puff's alpha kept).
pub const SNOW_GROW: [f32; 2] = [3.6, 4.4];
pub const SNOW_UP: [f32; 2] = [0.47, 0.62];
pub const SNOW_GRAVITY: f32 = 0.5 * 9.81;
pub const SNOW_STILL_COVER: f32 = 0.5 * DUST_STILL_COVER;
/// The GT2 surface class GT4's snow roads store (dirt): the class that sprays snow on a snow course.
pub const SNOW_SURFACE: u8 = 5;
/// Coverage: in over `IN_TICKS`, out as (1 - age / life) ^ `OUT_POWER`.
const IN_TICKS: f32 = 2.0;
const OUT_POWER: f32 = 1.5;
/// A puff's center stays this share of its radius over the ground plane it was born on.
const FLOOR: f32 = 0.5;

/// One live puff.
#[derive(Clone, Copy, Debug)]
struct Live {
    kind: PuffKind,
    pos: [f32; 3],
    vel: [f32; 3],
    /// The ground plane it was born on: a point and the up.
    g0: [f32; 3],
    up: [f32; 3],
    r: f32,
    grow: f32,
    slow: f32,
    r_max: f32,
    drag: f32,
    rise: f32,
    peak: f32,
    angle: f32,
    spin: f32,
    color: [f32; 3],
    image: u8,
    age: u16,
    life: u16,
    /// The draw state at the step before (center, radius, coverage, turn).
    was: ([f32; 3], f32, f32, f32),
}

impl Live {
    fn cover(&self) -> f32 {
        let a = f32::from(self.age);
        let rise = ((a + 1.0) / IN_TICKS).min(1.0);
        let fall = (1.0 - a / f32::from(self.life.max(1))).max(0.0).powf(OUT_POWER);
        self.peak * rise * fall
    }

    fn puff(&self) -> Puff {
        Puff {
            kind: self.kind,
            at: [self.was.0, self.pos],
            radius: [self.was.1, self.r],
            cover: [self.was.2, self.cover()],
            angle: [self.was.3, self.angle],
            color: self.color,
            image: self.image,
        }
    }
}

/// One wheel's history: its contact point at the last step and GT2's intensity held over its pulse.
#[derive(Clone, Copy, Debug, Default)]
struct Wheel {
    prev: Option<[f32; 3]>,
    held: u8,
    left: u8,
}

/// One wheel as a step reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelIn {
    /// The tire's contact with the road (draw space, meters).
    pub contact: [f32; 3],
    /// GT2's surface class (0..7).
    pub surface: u8,
    /// GT2's smoke intensity byte (0 on the ticks its pulse skips).
    pub intensity: u8,
    /// The slip ratio (0 rolling; 1 locked or spinning at twice the road; NaN unknown).
    pub slip: f32,
}

/// One car as a step reads it: its axes (draw space, unit: right, up, forward) and wheels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarIn {
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    pub wheels: [WheelIn; 4],
}

/// The race's puff pool.
#[derive(Clone, Debug, Default)]
pub struct WheelFx {
    live: Vec<Live>,
    wheels: Vec<[Wheel; 4]>,
    steps: u64,
    /// The puffs as the picture reads them (made at each step).
    shot: Arc<[Puff]>,
    /// The last step only held the pool (no new state since).
    held: bool,
    /// The course is a snow course: its dirt sprays snow ([`SNOW_SURFACE`]).
    snow: bool,
}

impl WheelFx {
    /// An empty pool for a race on a course whose loose ground is snow (`snow`: the course physics' `snow`) or not.
    pub fn new(snow: bool) -> WheelFx {
        WheelFx {
            snow,
            ..WheelFx::default()
        }
    }

    /// The puffs for the draw snapshot.
    pub fn shot(&self) -> Arc<[Puff]> {
        self.shot.clone()
    }

    /// How many puffs live.
    pub fn len(&self) -> usize {
        self.live.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    /// A tick without a physics step (paused): the puffs stay where they are, not blended.
    pub fn hold(&mut self) {
        if self.held {
            return;
        }
        for p in &mut self.live {
            p.was = (p.pos, p.r, p.cover(), p.angle);
        }
        self.shot = self.live.iter().map(Live::puff).collect();
        self.held = true;
    }

    /// One tick of the race in the race world `world` (read only).
    pub fn step_race(&mut self, world: &race_state::RaceWorld) {
        let t0 = std::time::Instant::now();
        let cars = cars_in(world);
        self.step(&cars);
        if debug_on()
            && let Some(c) = cars.first()
        {
            let w: Vec<String> = c
                .wheels
                .iter()
                .zip(self.wheels.first().into_iter().flatten())
                .map(|(w, h)| format!("s{} i{} h{} slip {:.2}", w.surface, w.intensity, h.held, w.slip))
                .collect();
            eprintln!(
                "wheelfx: step {} puffs {} car 0: {}",
                self.steps,
                self.live.len(),
                w.join(", ")
            );
        }
        crate::race_stats::since(crate::race_stats::RaceStat::WheelFxStepNs, t0);
    }

    /// One tick with `cars`.
    pub fn step(&mut self, cars: &[CarIn]) {
        self.held = false;
        self.steps = self.steps.wrapping_add(1);
        // a jump (a restart, a reset, another race's cars): start again
        let jumped = self.wheels.len() != cars.len()
            || cars.iter().zip(&self.wheels).any(|(c, h)| {
                c.wheels
                    .iter()
                    .zip(h)
                    .any(|(w, hw)| hw.prev.is_some_and(|p| dist(p, w.contact) > JUMP_M))
            });
        if jumped {
            self.live.clear();
            self.wheels = vec![[Wheel::default(); 4]; cars.len()];
        }
        // the old puffs move on
        self.live.retain_mut(|p| {
            p.was = (p.pos, p.r, p.cover(), p.angle);
            p.age = p.age.saturating_add(1);
            if p.age >= p.life {
                return false;
            }
            let keep = (1.0 - p.drag * DT).max(0.0);
            for k in 0..3 {
                p.vel[k] = p.vel[k] * keep + p.up[k] * p.rise * DT;
                p.pos[k] += p.vel[k] * DT;
            }
            p.r = (p.r + p.grow * DT).min(p.r_max);
            p.grow *= (1.0 - p.slow * DT).max(0.0);
            p.angle += p.spin * DT / p.r.max(1.0);
            // kept over the ground it was born on
            let h = dot(sub(p.pos, p.g0), p.up);
            let floor = FLOOR * p.r;
            if h < floor {
                for k in 0..3 {
                    p.pos[k] += p.up[k] * (floor - h);
                }
                let into = dot(p.vel, p.up);
                if into < 0.0 {
                    for k in 0..3 {
                        p.vel[k] -= p.up[k] * into;
                    }
                }
            }
            true
        });
        // new puffs from every wheel
        let step = self.steps as u32;
        for (ci, car) in cars.iter().enumerate() {
            for (wi, w) in car.wheels.iter().enumerate() {
                let h = &mut self.wheels[ci][wi];
                let v = match h.prev {
                    Some(p) => sub(w.contact, p).map(|d| d / DT),
                    None => [0.0; 3],
                };
                h.prev = Some(w.contact);
                if w.intensity > 0 {
                    h.held = w.intensity;
                    h.left = HOLD_TICKS;
                } else if h.left > 0 {
                    h.left -= 1;
                } else {
                    h.held = 0;
                }
                let held = h.held;
                let seed = (ci as u32) << 2 | wi as u32;
                spawn(&mut self.live, step, seed, car, w, held, v, self.snow);
            }
        }
        // the pool's cap: the oldest go first
        if self.live.len() > POOL {
            let over = self.live.len() - POOL;
            self.live.drain(..over);
        }
        self.shot = self.live.iter().map(Live::puff).collect();
    }
}

/// `GTL_WHEELFX_DEBUG=1` (a measuring aid): each step prints the live count and car 0's wheels (surface, GT2's
/// intensity and its held value, slip ratio).
fn debug_on() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("GTL_WHEELFX_DEBUG").is_ok_and(|v| v == "1"))
}

/// The wheel's strength for smoke (tarmac) or dust (the rest), 0 for none, and the kind.
pub fn strength(car: &CarIn, w: &WheelIn, held: u8, v: [f32; 3]) -> Option<(PuffKind, f32)> {
    let side = dot(v, car.right).abs();
    let along = dot(v, car.forward).abs();
    let speed = (dot(v, v)).sqrt();
    match w.surface {
        0 | 1 => {
            let slip = if w.slip.is_finite() { w.slip.abs() } else { 0.0 };
            let spin = ((slip - SPIN_FROM) / SPIN_SPAN).clamp(0.0, 1.0);
            let angle = side.atan2(along.max(0.5)).to_degrees();
            let slide = ((angle - SLIDE_DEG[0]) / (SLIDE_DEG[1] - SLIDE_DEG[0])).clamp(0.0, 1.0)
                * ((side - SLIDE_MS[0]) / (SLIDE_MS[1] - SLIDE_MS[0])).clamp(0.0, 1.0);
            let gt2 = if held >= 128 { GT2_SMOKE } else { 0.0 };
            let s = spin.max(slide).max(gt2);
            (s > 0.01).then_some((PuffKind::Smoke, s))
        }
        2..=5 => {
            let spin = ((f32::from(held) - DUST_INTENSITY_BASE) / (255.0 - DUST_INTENSITY_BASE)).clamp(0.0, 1.0);
            let slide = (side / DUST_SLIDE_MS).min(1.0) * DUST_SLIDE_SHARE;
            let run = (speed / DUST_SPEED_MS).min(1.0) * DUST_SPEED_SHARE;
            let s = (spin * DUST_SPIN_SHARE + slide + run).min(DUST_MAX) * DUST_SURFACE[usize::from(w.surface)];
            (s > 0.01).then_some((PuffKind::Dust, s))
        }
        _ => None,
    }
}

/// The kind a wheel's puffs take on a course with or without snow: dirt's dust is snow on a snow course (GT4
/// swaps only the dirt kind's row, so grass, gravel, sand and tarmac stay as they are).
pub fn on_course(kind: PuffKind, surface: u8, snow: bool) -> PuffKind {
    if snow && kind == PuffKind::Dust && surface == SNOW_SURFACE {
        PuffKind::Snow
    } else {
        kind
    }
}

/// The puffs one wheel raises this step (`seed`: car and wheel; `v`: the contact's velocity, m/s; `snow`: a snow
/// course).
#[allow(clippy::too_many_arguments)]
fn spawn(out: &mut Vec<Live>, step: u32, seed: u32, car: &CarIn, w: &WheelIn, held: u8, v: [f32; 3], snow: bool) {
    let Some((kind, s)) = strength(car, w, held, v) else {
        return;
    };
    let kind = on_course(kind, w.surface, snow);
    let rate = match kind {
        PuffKind::Smoke => SMOKE_RATE,
        PuffKind::Dust | PuffKind::Snow => DUST_RATE,
    };
    let want = rate * s;
    let n = want.floor() as u32 + u32::from(unit(hash3(step, seed, 0xF00D)) < want.fract());
    let speed = dot(v, v).sqrt();
    for i in 0..n {
        let r = |k: u32| unit(hash3(step, seed, (i << 5) | k));
        let between = |k: u32, a: [f32; 2]| a[0] + (a[1] - a[0]) * r(k);
        let sign = |k: u32| if r(k) < 0.5 { -1.0 } else { 1.0 };
        let (up, fwd, right) = (car.up, car.forward, car.right);
        let p = match kind {
            PuffKind::Smoke => {
                let inherit = between(1, SMOKE_INHERIT);
                let back = between(2, [0.1, 0.35]);
                let pos: [f32; 3] = core::array::from_fn(|k| {
                    w.contact[k] + up[k] * 0.2 - fwd[k] * back + right[k] * (r(3) - 0.5) * 0.2
                });
                let vel: [f32; 3] = core::array::from_fn(|k| v[k] * inherit + right[k] * (r(4) - 0.5) * 0.8);
                let peak = between(5, SMOKE_COVER) * (0.45 + 0.55 * s.min(1.0));
                Live {
                    kind,
                    pos,
                    vel,
                    g0: w.contact,
                    up,
                    r: between(6, SMOKE_R),
                    grow: between(7, SMOKE_GROW),
                    slow: SMOKE_GROW_SLOW,
                    r_max: SMOKE_R_MAX,
                    drag: SMOKE_DRAG,
                    rise: between(8, SMOKE_RISE) * SMOKE_DRAG,
                    peak,
                    angle: r(9) * std::f32::consts::TAU,
                    spin: sign(10) * 114f32.to_radians(),
                    color: SMOKE_COLOR,
                    image: (r(11) * 4.0) as u8 & 3,
                    age: 0,
                    life: SMOKE_LIFE[0] + (r(12) * f32::from(SMOKE_LIFE[1] - SMOKE_LIFE[0])) as u16,
                    was: (pos, 0.0, 0.0, 0.0),
                }
            }
            PuffKind::Dust | PuffKind::Snow => {
                let is_snow = kind == PuffKind::Snow;
                let inherit = between(1, DUST_INHERIT);
                let spin = ((f32::from(held) - DUST_INTENSITY_BASE) / (255.0 - DUST_INTENSITY_BASE)).clamp(0.0, 1.0);
                let back = between(2, DUST_BACK) * (1.0 + 1.5 * spin);
                let upv = between(3, if is_snow { SNOW_UP } else { DUST_UP });
                let across = (r(4) - 0.5) * 2.0 * DUST_SIDE;
                let pos: [f32; 3] = core::array::from_fn(|k| {
                    w.contact[k] + up[k] * 0.25 - fwd[k] * between(5, [0.3, 0.6]) + right[k] * (r(13) - 0.5) * 0.3
                });
                let vel: [f32; 3] =
                    core::array::from_fn(|k| v[k] * inherit - fwd[k] * back + up[k] * upv + right[k] * across);
                let still = if is_snow { SNOW_STILL_COVER } else { DUST_STILL_COVER };
                let at_speed = still + DUST_SPEED_COVER * (speed / DUST_SPEED_MS).min(1.0);
                let ground = DUST_SURFACE[usize::from(w.surface & 7)].max(0.3);
                let peak = (between(6, DUST_COVER) * at_speed * ground).min(0.7);
                let color = match w.surface {
                    _ if is_snow => SNOW_COLOR,
                    2 => GRASS_DUST_COLOR,
                    3 => GRAVEL_DUST_COLOR,
                    _ => DUST_COLOR,
                };
                let shade = between(7, [0.92, 1.06]);
                Live {
                    kind,
                    pos,
                    vel,
                    g0: w.contact,
                    up,
                    r: between(8, DUST_R),
                    grow: between(9, if is_snow { SNOW_GROW } else { DUST_GROW }),
                    slow: DUST_GROW_SLOW,
                    r_max: DUST_R_MAX,
                    drag: DUST_DRAG,
                    rise: if is_snow { -SNOW_GRAVITY } else { DUST_RISE },
                    peak,
                    angle: r(10) * std::f32::consts::TAU,
                    spin: sign(11) * between(12, [0.2, 0.9]),
                    color: color.map(|c| (c * shade).min(1.0)),
                    image: (r(14) * 4.0) as u8 & 3,
                    age: 0,
                    life: DUST_LIFE[0] + (r(15) * f32::from(DUST_LIFE[1] - DUST_LIFE[0])) as u16,
                    was: (pos, 0.0, 0.0, 0.0),
                }
            }
        };
        // born now: drawn from its own place at its own size, fading in from nothing
        out.push(Live {
            was: (p.pos, p.r, 0.0, p.angle),
            ..p
        });
    }
}

/// Every car of the race world `w` as a step reads it.
pub fn cars_in(w: &race_state::RaceWorld) -> Vec<CarIn> {
    let p = &w.physics;
    p.motion
        .rows
        .iter()
        .zip(&p.look.rows)
        .zip(&p.wheel_effects.rows)
        .map(|((s, look), fx)| {
            let m = &s.rotation;
            // the render rotation's columns are the car's axes (as race_draw's `affine`)
            let col = |j: usize| -> [f32; 3] { [m[0][j] as f32, m[1][j] as f32, m[2][j] as f32] };
            let up = normalized(col(1)).unwrap_or([0.0, 1.0, 0.0]);
            let place = |i: usize| -> [f32; 3] {
                let p = s.wheels[i].place;
                let r = look.tires[(i / 2).min(1)].radius_m;
                let r = if r.is_finite() && r > 0.05 { r } else { 0.3 };
                let local = [p[0], p[1] - r, p[2]];
                core::array::from_fn(|a| (s.position[a] + (0..3).map(|j| m[a][j] * local[j]).sum::<f64>()) as f32)
            };
            let contacts: [[f32; 3]; 4] = core::array::from_fn(place);
            // forward from the rear axle to the front one (the record's axis sign does not matter)
            let front = mid(contacts[0], contacts[1]);
            let rear = mid(contacts[2], contacts[3]);
            let forward = normalized(sub(front, rear))
                .or_else(|| normalized(col(2)))
                .unwrap_or([0.0, 0.0, 1.0]);
            let right = normalized(cross(forward, up)).unwrap_or([1.0, 0.0, 0.0]);
            CarIn {
                right,
                up,
                forward,
                wheels: core::array::from_fn(|i| WheelIn {
                    contact: contacts[i],
                    surface: fx[i].surface.min(7),
                    intensity: fx[i].smoke,
                    slip: fx[i].slip,
                }),
            }
        })
        .collect()
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mid(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub(a, b);
    dot(d, d).sqrt()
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
    (l.is_finite() && l > 1e-6).then(|| a.map(|v| v / l))
}

#[cfg(test)]
mod tests;
